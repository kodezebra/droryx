use crate::modules::{self, Module};
use crate::state::{ModuleId, Role, State};
use crate::theme;
use std::path::PathBuf;
use ui_kit::components;
use ui_kit::icons::Icon;
use ui_kit::theme as kit_theme;
use ui_kit::tokens::{RADII, SPACING, TYPE};
use ui_shell::egui;
use ui_shell::regions::{self, Command, Palette, Window};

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

        regions::status(ui, |ui| self.status(ui));

        // One navigation mechanism: the labelled tab strip inside the workspace.
        // The right rail is product code; ui-shell has no such region. On a
        // narrow window it shrinks, and with no patient pinned it yields the
        // space back entirely so fields and actions never clip.
        let wide = ui.available_width() >= 1100.0;
        if wide || self.state.pinned_patient.is_some() {
            let rail_width = if wide {
                (ui.available_width() * 0.26).clamp(220.0, 300.0)
            } else {
                180.0
            };
            egui::Panel::right("clinic_patient_rail")
                .exact_size(rail_width)
                .resizable(false)
                .show(ui, |ui| self.patient_rail(ui));
        }

        regions::workspace(ui, |ui| {
            self.tabs(ui);
            ui.add_space(SPACING.sm);
            if let Some(module) = self.modules.iter_mut().find(|m| m.id() == active) {
                module.draw(ui, &mut self.state);
            }
        });
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        let mut tabs = Vec::new();
        for module in &self.state.modules {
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
            let icon = self
                .modules
                .iter()
                .find(|m| m.id() == *module)
                .map(|m| m.icon())
                .unwrap_or_else(|| modules::icon_for(*module));
            tabs.push((label, icon, module.hotkey()));
        }
        if let Some(next) =
            underline_tabs(ui, egui::Id::new("clinic_tabs"), &tabs, self.state.active)
        {
            self.state.active = next;
        }
    }

    fn patient_rail(&mut self, ui: &mut egui::Ui) {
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
            .find(|v| Some(&v.id) == self.state.pinned_visit.as_ref());
        if let Some(v) = visit {
            components::caption(ui, &format!("#{} · {}", v.queue_no, v.status));
        }
        // The allergy is a callout, not a badge, and is visible in every role.
        if !patient.allergies.is_empty() {
            self.allergy_callout(ui, &patient.allergies);
        }
        ui.separator();

        components::section_title(ui, "This visit");
        components::caption(ui, "Today's lines, newest first.");
        let clinical = self.state.role() == Role::Clinician;
        for line in &self.state.lines {
            ui.horizontal(|ui| {
                ui.label(&line.name);
                if !clinical {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        crate::modules::status_badge(ui, line.status());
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
        ui.add_sized(
            [ui.available_width(), 44.0],
            egui::Button::new("Next patient"),
        )
        .clicked()
        .then(|| self.state.next_patient());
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

    fn status(&mut self, ui: &mut egui::Ui) {
        let muted = kit_theme::current(ui.ctx()).text_muted;
        // The role switcher stays, but it is named rather than three orphan
        // labels. The patient lives in the banner, not in the chrome.
        ui.label("Working as:");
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
        regions::status_item(ui, Icon::OFFLINE, "Local only · working", muted.into());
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

/// The POS page-tab language, adapted for the clinic: one row of icon + word,
/// a baseline rule, a tinted active cell and a sliding accent underline.
/// Unlike GenOffice's document tabs, clinic tabs are fixed role-scoped
/// destinations — nothing to close, rename, reorder or tear off.
fn underline_tabs(
    ui: &mut egui::Ui,
    id: egui::Id,
    tabs: &[(String, Icon, &'static str)],
    selected: usize,
) -> Option<usize> {
    const HEIGHT: f32 = 44.0;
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
    for (index, (label, icon, hotkey)) in tabs.iter().enumerate() {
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
        let response = response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("{} ({})", label, hotkey));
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
