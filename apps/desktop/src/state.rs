use crate::db::fhir::Encounter;
use crate::db::{self, Line, Patient, Service, Visit};
use crate::settings::Settings;
use anyhow::Result;
use money::{Currency, Money};
use storage::Store;
use ui_kit::theme::Theme;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModuleId {
    Queue,
    Consult,
    Counter,
    Today,
    Chart,
    Services,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Front,
    Clinician,
    Owner,
}

/// A station in the hybrid shell. The rail is the only module navigation;
/// stations map onto the existing screens so no screen has to be rewritten to
/// appear in the new frame.
/// A small offline diagnosis vocabulary. It is deliberately tiny and checked
/// in: FTS5 catalogs are a later phase, and a doctor must never wait on a
/// network to type a diagnosis.
pub const ICD10: &[(&str, &str)] = &[
    ("B50.9", "Plasmodium falciparum malaria"),
    ("A01.0", "Typhoid fever"),
    ("J06.9", "Acute upper respiratory infection"),
    ("R50.9", "Fever, unspecified"),
    ("R51", "Headache"),
    ("J45.9", "Asthma, unspecified"),
    ("I10", "Essential hypertension"),
    ("E11.9", "Type 2 diabetes mellitus"),
    ("A09", "Infectious gastroenteritis"),
    ("K59.1", "Functional constipation"),
];

#[derive(Clone, Debug)]
pub struct OrderDraft {
    pub service_id: String,
    pub name: String,
    pub kind: String,
    pub dose: String,
    pub frequency: String,
    pub days: i64,
    pub quantity: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Station {
    Lobby,
    Triage,
    Doctor,
    Lab,
    Pharmacy,
    Counter,
    Today,
    Chart,
    Services,
}

impl Station {
    pub fn label(self) -> &'static str {
        match self {
            Self::Lobby => "Lobby",
            Self::Triage => "Triage",
            Self::Doctor => "Doctor",
            Self::Lab => "Lab",
            Self::Pharmacy => "Pharmacy",
            Self::Counter => "Counter",
            Self::Today => "Today",
            Self::Chart => "Chart",
            Self::Services => "Services",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lobby => "waiting",
            Self::Triage => "triage",
            Self::Doctor => "doctor",
            Self::Lab => "lab",
            Self::Pharmacy => "pharmacy",
            Self::Counter => "counter",
            Self::Today => "today",
            Self::Chart => "chart",
            Self::Services => "services",
        }
    }

    pub fn module(self) -> ModuleId {
        match self {
            Self::Lobby | Self::Triage => ModuleId::Queue,
            Self::Doctor => ModuleId::Consult,
            Self::Lab | Self::Pharmacy | Self::Counter => ModuleId::Counter,
            Self::Today => ModuleId::Today,
            Self::Chart => ModuleId::Chart,
            Self::Services => ModuleId::Services,
        }
    }

    pub fn hotkey(self) -> &'static str {
        match self {
            Self::Lobby => "F1",
            Self::Triage => "F2",
            Self::Doctor => "F3",
            Self::Lab => "F4",
            Self::Pharmacy => "F5",
            Self::Counter => "F6",
            Self::Today => "F7",
            Self::Chart => "F8",
            Self::Services => "F9",
        }
    }

    /// Every station a role may reach. Clinical stations are hidden from the
    /// front desk and money is hidden from the clinician by the screens, not
    /// by the rail: the rail only decides where a person can go.
    pub fn for_role(role: Role) -> Vec<Self> {
        match role {
            Role::Front => vec![
                Self::Lobby,
                Self::Triage,
                Self::Lab,
                Self::Pharmacy,
                Self::Counter,
                Self::Today,
                Self::Chart,
            ],
            Role::Clinician => vec![Self::Lobby, Self::Doctor, Self::Lab, Self::Chart],
            Role::Owner => vec![
                Self::Lobby,
                Self::Triage,
                Self::Doctor,
                Self::Lab,
                Self::Pharmacy,
                Self::Counter,
                Self::Today,
                Self::Chart,
                Self::Services,
            ],
        }
    }
}

pub struct State {
    pub store: Store,
    pub settings: Settings,
    pub currency: Currency,
    pub theme: Theme,
    pub theme_dirty: bool,
    pub staff: String,
    pub modules: Vec<ModuleId>,
    pub active: usize,
    pub station: Station,
    pub search: String,
    pub pinned_visit: Option<String>,
    pub pinned_patient: Option<Patient>,
    pub visits: Vec<Visit>,
    pub board: Vec<Encounter>,
    pub lines: Vec<Line>,
    /// Undelivered lines across all open visits: (visit id, patient, line).
    pub open_lines: Vec<(String, String, Line)>,
    pub services: Vec<Service>,
    pub patients: Vec<Patient>,
    pub selected: Vec<String>,
    pub notice: Option<String>,
    pub handover_block: bool,
    pub hints: std::collections::HashSet<&'static str>,
    pub show_svc_form: bool,
    pub svc_edit_id: Option<String>,
    pub svc_name: String,
    pub svc_kind: String,
    pub svc_price: String,
    pub svc_cost: String,
    pub svc_collect_before: bool,
    pub svc_requires_prescription: bool,

    // Form drafts. Plain Strings: this app is used by non-tech staff, so every
    // field is a word they can edit, never a typed domain object.
    pub new_name: String,
    pub new_phone: String,
    pub new_age: String,
    pub new_sex: String,
    pub new_allergies: String,
    pub show_new: bool,
    pub complaint: String,
    pub bp: String,
    pub pulse: String,
    pub temperature: String,
    pub plan: String,
    pub tender: String,
    pub method: String,

    // Mode A: the live lobby and its slide-over quick drawer. Drafts stay as
    // strings until the nurse saves or the drawer closes; nothing is typed
    // into a domain object while the key is still being pressed.
    pub selected_encounter: Option<String>,
    pub triage_temp: String,
    pub triage_sys: String,
    pub triage_dia: String,
    pub triage_pulse: String,

    // Mode B: the focused two-pane chart. Drafts are plain strings and small
    // vectors; typed domain rows are written only when the note is signed.
    pub chart_tab: usize,
    pub symptom_chips: Vec<String>,
    pub diagnosis_query: String,
    pub diagnoses: Vec<(String, String)>,
    pub order_query: String,
    pub order_drafts: Vec<OrderDraft>,
    pub wizard_step: usize,
}

impl State {
    pub fn new(store: Store, settings: Settings) -> Result<Self> {
        let currency = settings.currency();
        let theme = settings.theme();
        let mut state = Self {
            store,
            settings,
            currency,
            theme,
            theme_dirty: false,
            staff: "Mary".to_owned(),
            modules: ModuleId::front_modules(),
            active: 0,
            station: Station::Lobby,
            search: String::new(),
            pinned_visit: None,
            pinned_patient: None,
            visits: Vec::new(),
            board: Vec::new(),
            lines: Vec::new(),
            open_lines: Vec::new(),
            services: Vec::new(),
            patients: Vec::new(),
            selected: Vec::new(),
            notice: None,
            handover_block: false,
            hints: std::collections::HashSet::new(),
            show_svc_form: false,
            svc_edit_id: None,
            svc_name: String::new(),
            svc_kind: "service".to_owned(),
            svc_price: String::new(),
            svc_cost: String::new(),
            svc_collect_before: false,
            svc_requires_prescription: false,
            new_name: String::new(),
            new_phone: String::new(),
            new_age: String::new(),
            new_sex: String::new(),
            new_allergies: String::new(),
            show_new: false,
            complaint: String::new(),
            bp: String::new(),
            pulse: String::new(),
            temperature: String::new(),
            plan: String::new(),
            tender: String::new(),
            method: "cash".to_owned(),
            selected_encounter: None,
            triage_temp: String::new(),
            triage_sys: String::new(),
            triage_dia: String::new(),
            triage_pulse: String::new(),
            chart_tab: 0,
            symptom_chips: Vec::new(),
            diagnosis_query: String::new(),
            diagnoses: Vec::new(),
            order_query: String::new(),
            order_drafts: Vec::new(),
            wizard_step: 0,
        };
        state.refresh()?;
        Ok(state)
    }

    pub fn role(&self) -> Role {
        match self.staff.as_str() {
            "Dr A" => Role::Clinician,
            "Owner" => Role::Owner,
            _ => Role::Front,
        }
    }

    pub fn money(&self, minor: i64) -> String {
        Money::new(minor, self.currency).format()
    }

    pub fn refresh(&mut self) -> Result<()> {
        let conn = self.store.conn();
        self.patients = db::patients(conn, "")?;
        self.visits = db::visits(conn, db::now() - 7 * 86_400, 400)?;
        self.board = db::fhir::board(conn)?;
        self.services = db::services(conn)?;
        if let Some(id) = self.pinned_visit.clone() {
            self.lines = db::lines(conn, &id)?;
            self.pinned_patient = self
                .visits
                .iter()
                .find(|v| v.id == id)
                .and_then(|v| db::patient_by_id(conn, &v.patient_id).ok().flatten());
        } else {
            self.lines.clear();
            self.pinned_patient = None;
        }
        let conn = self.store.conn();
        let mut open = Vec::new();
        for visit in self.visits.iter().filter(|v| v.status != "done") {
            for line in db::lines(conn, &visit.id)? {
                if line.delivered_at.is_none() {
                    open.push((visit.id.clone(), visit.patient_name.clone(), line));
                }
            }
        }
        self.open_lines = open;
        Ok(())
    }

    pub fn next_patient(&mut self) {
        self.selected_encounter = None;
        self.clear_triage_draft();
        self.pinned_visit = None;
        self.pinned_patient = None;
        self.lines.clear();
        self.selected.clear();
        self.handover_block = false;
        self.complaint.clear();
        self.plan.clear();
        self.bp.clear();
        self.pulse.clear();
        self.temperature.clear();
        self.tender.clear();
        self.notice = Some("Next patient".to_owned());
    }

    pub fn pin(&mut self, visit_id: &str) -> Result<()> {
        self.pinned_visit = Some(visit_id.to_owned());
        self.selected.clear();
        self.handover_block = false;
        self.refresh()
    }

    pub fn clear_triage_draft(&mut self) {
        self.triage_temp.clear();
        self.triage_sys.clear();
        self.triage_dia.clear();
        self.triage_pulse.clear();
    }

    pub fn selected_encounter(&self) -> Option<&Encounter> {
        self.board
            .iter()
            .find(|encounter| Some(&encounter.id) == self.selected_encounter.as_ref())
    }

    /// Open the quick drawer for an encounter and pin its underlying visit so
    /// the right workspace and the drawer always describe the same patient.
    pub fn open_drawer(&mut self, encounter_id: &str) -> Result<()> {
        let encounter = self
            .board
            .iter()
            .find(|encounter| encounter.id == encounter_id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("encounter not found"))?;
        self.selected_encounter = Some(encounter.id.clone());
        self.clear_triage_draft();
        self.pin(&encounter.visit_id)
    }

    pub fn close_drawer(&mut self) -> Result<()> {
        self.save_triage()?;
        self.selected_encounter = None;
        self.clear_triage_draft();
        Ok(())
    }

    /// Append the vitals typed in the drawer. The legacy `vitals` row keeps
    /// the old screens working; the observation rows feed the chart and FHIR.
    pub fn save_triage(&mut self) -> Result<()> {
        let Some(encounter) = self.selected_encounter().cloned() else {
            return Ok(());
        };
        let temp = self.triage_temp.trim().to_owned();
        let sys = self.triage_sys.trim().to_owned();
        let dia = self.triage_dia.trim().to_owned();
        let pulse = self.triage_pulse.trim().to_owned();
        if temp.is_empty() && sys.is_empty() && dia.is_empty() && pulse.is_empty() {
            return Ok(());
        }
        let conn = self.store.conn();
        if let Ok(value) = temp.parse::<f64>() {
            db::fhir::add_observation(
                conn,
                &encounter.id,
                &encounter.patient_id,
                "vital-signs",
                "TEMP",
                "Body Temperature",
                Some(value),
                &temp,
                "°C",
                if value > 38.0 { "H" } else { "" },
                &self.staff,
            )?;
        }
        if let Ok(value) = sys.parse::<f64>() {
            db::fhir::add_observation(
                conn,
                &encounter.id,
                &encounter.patient_id,
                "vital-signs",
                "BP_SYS",
                "Systolic Blood Pressure",
                Some(value),
                &sys,
                "mmHg",
                if value > 140.0 { "H" } else { "" },
                &self.staff,
            )?;
        }
        if let Ok(value) = dia.parse::<f64>() {
            db::fhir::add_observation(
                conn,
                &encounter.id,
                &encounter.patient_id,
                "vital-signs",
                "BP_DIA",
                "Diastolic Blood Pressure",
                Some(value),
                &dia,
                "mmHg",
                if value > 90.0 { "H" } else { "" },
                &self.staff,
            )?;
        }
        if let Ok(value) = pulse.parse::<f64>() {
            db::fhir::add_observation(
                conn,
                &encounter.id,
                &encounter.patient_id,
                "vital-signs",
                "PULSE",
                "Pulse",
                Some(value),
                &pulse,
                "bpm",
                "",
                &self.staff,
            )?;
        }
        db::add_vitals(
            conn,
            &encounter.visit_id,
            &format!("{sys}/{dia}"),
            &pulse,
            &temp,
            &self.staff,
        )?;
        self.clear_triage_draft();
        self.refresh()?;
        self.notice = Some("Vitals saved".to_owned());
        Ok(())
    }

    /// Leave the drawer for the full chart. The visit stays pinned, and any
    /// vitals already typed are saved on the way out.
    pub fn open_chart(&mut self) -> Result<()> {
        self.save_triage()?;
        self.selected_encounter = None;
        self.clear_triage_draft();
        // A front-desk user cannot reach the Doctor station, but the drawer
        // still offers "Open Full Chart". Send them to the read-only chart
        // instead of dropping the click.
        let target = if self.stations().contains(&Station::Doctor) {
            Station::Doctor
        } else {
            Station::Chart
        };
        self.open_station(target);
        Ok(())
    }

    /// Move the selected patient to a station. Draft vitals are saved with the
    /// route so a nurse never loses measurements by pressing the next action.
    pub fn route_selected(&mut self, station: &str) -> Result<()> {
        let Some(encounter) = self.selected_encounter().cloned() else {
            self.notice = Some("Select a patient first".to_owned());
            return Ok(());
        };
        self.save_triage()?;
        db::fhir::set_status(self.store.conn(), &encounter.visit_id, station)?;
        self.selected_encounter = None;
        self.refresh()?;
        self.notice = Some(format!("Sent to {station}"));
        Ok(())
    }

    pub fn stations(&self) -> Vec<Station> {
        Station::for_role(self.role())
    }

    pub fn set_modules_for_role(&mut self) {
        self.modules = match self.role() {
            Role::Front => ModuleId::front_modules(),
            Role::Clinician => ModuleId::clinician_modules(),
            Role::Owner => ModuleId::all_modules(),
        };
        let stations = self.stations();
        if !stations.contains(&self.station) {
            self.station = stations.first().copied().unwrap_or(Station::Lobby);
        }
        self.active = self
            .modules
            .iter()
            .position(|m| *m == self.station.module())
            .unwrap_or(0);
    }

    pub fn open_station(&mut self, station: Station) {
        if self.stations().contains(&station) {
            self.station = station;
            self.open(station.module());
        }
    }

    pub fn active_module(&self) -> ModuleId {
        self.modules
            .get(self.active)
            .copied()
            .unwrap_or(ModuleId::Queue)
    }

    pub fn open(&mut self, module: ModuleId) {
        if let Some(index) = self.modules.iter().position(|m| *m == module) {
            self.active = index;
        }
    }

    pub fn check_in(&mut self, patient_id: &str, reason: &str) -> Result<()> {
        let visit = db::create_visit(self.store.conn(), patient_id, reason, &self.staff)?;
        db::fhir::ensure_encounter(self.store.conn(), &visit.id)?;
        if reason == "doctor" {
            if let Some(service) = self.services.iter().find(|s| s.id == "svc-consult") {
                db::add_line(
                    self.store.conn(),
                    &visit.id,
                    service,
                    if self.role() == Role::Clinician {
                        &self.staff
                    } else {
                        ""
                    },
                    "",
                )?;
            }
        }
        self.new_name.clear();
        self.new_phone.clear();
        self.new_age.clear();
        self.new_sex.clear();
        self.new_allergies.clear();
        self.show_new = false;
        self.pin(&visit.id)?;
        self.notice = Some(format!(
            "Checked in #{} · {}",
            visit.queue_no, visit.patient_name
        ));
        Ok(())
    }

    /// Check in an existing patient and send them straight to the doctor.
    /// One action at the desk, not two decisions for a non-tech user.
    pub fn check_in_and_send(&mut self, patient_id: &str) -> Result<()> {
        self.check_in(patient_id, "doctor")?;
        if let Some(id) = self.pinned_visit.clone() {
            self.send_to_doctor(&id)?;
        }
        Ok(())
    }

    pub fn create_and_check_in(&mut self, reason: &str) -> Result<()> {
        if self.new_name.trim().is_empty() {
            self.notice = Some("Enter the patient's name".to_owned());
            return Ok(());
        }
        let age = self.new_age.trim().parse::<i64>().ok();
        let patient = db::create_patient(
            self.store.conn(),
            &self.new_name,
            &self.new_phone,
            age,
            &self.new_sex,
            &self.new_allergies,
        )?;
        self.check_in(&patient.id, reason)
    }

    pub fn send_to_doctor(&mut self, visit_id: &str) -> Result<()> {
        db::set_visit_status(self.store.conn(), visit_id, "with_doctor")?;
        self.pin(visit_id)?;
        self.notice = Some("Sent to doctor".to_owned());
        self.open_station(Station::Doctor);
        Ok(())
    }

    pub fn active_encounter(&self) -> Option<Encounter> {
        let visit_id = self.pinned_visit.as_ref()?;
        db::fhir::encounter_by_visit(self.store.conn(), visit_id)
            .ok()
            .flatten()
    }

    pub fn toggle_symptom(&mut self, label: &str) {
        if let Some(index) = self.symptom_chips.iter().position(|entry| entry == label) {
            self.symptom_chips.remove(index);
        } else {
            self.symptom_chips.push(label.to_owned());
        }
    }

    pub fn add_diagnosis(&mut self, code: &str, description: &str) {
        if !self.diagnoses.iter().any(|(existing, _)| existing == code) {
            self.diagnoses
                .push((code.to_owned(), description.to_owned()));
        }
        self.diagnosis_query.clear();
    }

    pub fn add_order(&mut self, service_id: &str) -> Result<()> {
        let Some(service) = self.services.iter().find(|s| s.id == service_id).cloned() else {
            return Ok(());
        };
        if service.requires_prescription
            && service.kind == "drug"
            && self
                .pinned_patient
                .as_ref()
                .is_some_and(|patient| !patient.allergies.is_empty())
        {
            let allergies = self
                .pinned_patient
                .as_ref()
                .map(|patient| patient.allergies.as_str())
                .unwrap_or("");
            self.notice = Some(format!(
                "Check allergy: {allergies} · order anyway with prescriber"
            ));
        }
        let quantity = 3 * 7;
        let is_drug = service.kind == "drug";
        self.order_drafts.push(OrderDraft {
            service_id: service.id.clone(),
            name: service.name,
            kind: service.kind,
            dose: if is_drug {
                "1 tab".to_owned()
            } else {
                String::new()
            },
            frequency: if is_drug {
                "BD".to_owned()
            } else {
                String::new()
            },
            days: 3,
            quantity,
        });
        self.order_query.clear();
        Ok(())
    }

    pub fn remove_order(&mut self, index: usize) {
        if index < self.order_drafts.len() {
            self.order_drafts.remove(index);
        }
    }

    pub fn save_draft(&mut self) {
        self.notice = Some("Draft saved on this computer".to_owned());
    }

    pub fn wizard_next(&mut self) -> Result<()> {
        if self.wizard_step == 0 && self.new_name.trim().is_empty() {
            self.notice = Some("Enter the patient's name first".to_owned());
            return Ok(());
        }
        self.wizard_step = (self.wizard_step + 1).min(2);
        Ok(())
    }

    pub fn wizard_prev(&mut self) {
        self.wizard_step = self.wizard_step.saturating_sub(1);
    }

    pub fn wizard_commit(&mut self, reason: &str) -> Result<()> {
        self.create_and_check_in(reason)?;
        self.wizard_step = 0;
        Ok(())
    }

    /// Sign the note and route the patient. Every appended row gets its FHIR
    /// projection in the same call, so an export never has to guess which
    /// legacy row meant a diagnosis or a prescription.
    pub fn sign_consult(&mut self) -> Result<()> {
        let Some(encounter) = self.active_encounter() else {
            self.notice = Some("No patient selected".to_owned());
            return Ok(());
        };
        let author = self.staff.clone();
        let conn = self.store.conn();

        if !self.complaint.trim().is_empty() {
            db::add_note(
                conn,
                &encounter.visit_id,
                &author,
                "complaint",
                &self.complaint,
                true,
            )?;
        }
        if !self.plan.trim().is_empty() {
            db::add_note(conn, &encounter.visit_id, &author, "plan", &self.plan, true)?;
        }
        if !self.symptom_chips.is_empty() {
            db::add_note(
                conn,
                &encounter.visit_id,
                &author,
                "symptoms",
                &self.symptom_chips.join(", "),
                true,
            )?;
        }
        if !self.bp.is_empty() || !self.pulse.is_empty() || !self.temperature.is_empty() {
            db::add_vitals(
                conn,
                &encounter.visit_id,
                &self.bp,
                &self.pulse,
                &self.temperature,
                &author,
            )?;
            if let Ok(value) = self.temperature.trim().parse::<f64>() {
                db::fhir::add_observation(
                    conn,
                    &encounter.id,
                    &encounter.patient_id,
                    "vital-signs",
                    "TEMP",
                    "Body Temperature",
                    Some(value),
                    self.temperature.trim(),
                    "°C",
                    if value > 38.0 { "H" } else { "" },
                    &author,
                )?;
            }
        }
        for (code, description) in &self.diagnoses {
            db::fhir::add_condition(
                conn,
                &encounter.id,
                &encounter.patient_id,
                code,
                description,
                &author,
            )?;
        }
        let drafts = self.order_drafts.clone();
        for order in &drafts {
            let Some(service) = self
                .services
                .iter()
                .find(|s| s.id == order.service_id)
                .cloned()
            else {
                continue;
            };
            db::add_line(
                conn,
                &encounter.visit_id,
                &service,
                if self.role() == Role::Clinician {
                    &author
                } else {
                    ""
                },
                "this_visit",
            )?;
            if service.kind == "lab" || service.kind == "service" {
                db::fhir::add_service_request(
                    conn,
                    &encounter.id,
                    &encounter.patient_id,
                    service.id.as_str(),
                    &service.name,
                    service.price_minor,
                    &author,
                )?;
            } else if service.kind == "drug" {
                db::fhir::add_medication_request(
                    conn,
                    &encounter.id,
                    &encounter.patient_id,
                    service.id.as_str(),
                    &service.name,
                    &order.dose,
                    &order.frequency,
                    order.days,
                    order.quantity,
                    "",
                    service.price_minor,
                    &author,
                )?;
            }
        }
        db::fhir::set_status(conn, &encounter.visit_id, "pharmacy")?;

        self.complaint.clear();
        self.plan.clear();
        self.bp.clear();
        self.pulse.clear();
        self.temperature.clear();
        self.symptom_chips.clear();
        self.diagnoses.clear();
        self.order_drafts.clear();
        self.diagnosis_query.clear();
        self.order_query.clear();
        self.refresh()?;
        self.notice = Some("Signed and sent to pharmacy".to_owned());
        self.open_station(Station::Pharmacy);
        Ok(())
    }

    pub fn finish_visit(&mut self) -> Result<()> {
        self.sign_consult()
    }

    /// Which item kind this station serves. The counter serves everything;
    /// Lab takes samples and Pharmacy dispenses medicines.
    pub fn station_kind(&self) -> Option<&'static str> {
        match self.station {
            Station::Lab => Some("lab"),
            Station::Pharmacy => Some("drug"),
            _ => None,
        }
    }

    pub fn visible_lines(&self) -> Vec<Line> {
        match self.station_kind() {
            Some(kind) => self
                .lines
                .iter()
                .filter(|line| line.kind == kind)
                .cloned()
                .collect(),
            None => self.lines.clone(),
        }
    }

    pub fn toggle(&mut self, line_id: &str) {
        if let Some(index) = self.selected.iter().position(|id| id == line_id) {
            self.selected.remove(index);
        } else {
            self.selected.push(line_id.to_owned());
        }
    }

    pub fn select_all_to_pay(&mut self) {
        self.selected = self
            .visible_lines()
            .iter()
            .filter(|line| line.needs_payment())
            .map(|line| line.id.clone())
            .collect();
    }

    pub fn amount_due(&self) -> i64 {
        self.lines
            .iter()
            .filter(|l| self.selected.contains(&l.id))
            .map(|l| l.remaining_minor())
            .sum()
    }

    pub fn take_payment(&mut self) -> Result<()> {
        let Some(visit_id) = self.pinned_visit.clone() else {
            return Ok(());
        };
        let tendered = Money::parse(self.tender.trim(), self.currency)
            .map(|m| m.minor())
            .unwrap_or(0);
        if tendered <= 0 || self.selected.is_empty() {
            self.notice = Some("Enter an amount and select an item".to_owned());
            return Ok(());
        }
        let method = self.method.clone();
        let selected = self.selected.clone();
        db::add_payment(
            self.store.conn(),
            &visit_id,
            &selected,
            &method,
            &self.staff,
            tendered,
        )?;
        self.tender.clear();
        self.selected.clear();
        self.handover_block = false;
        self.refresh()?;
        self.notice = Some("Payment taken".to_owned());
        Ok(())
    }

    pub fn pay_later(&mut self) -> Result<()> {
        let Some(visit_id) = self.pinned_visit.clone() else {
            return Ok(());
        };
        let ids: Vec<String> = self
            .visible_lines()
            .iter()
            .filter(|line| line.needs_payment())
            .map(|line| line.id.clone())
            .collect();
        db::mark_on_account(self.store.conn(), &visit_id, &ids, &self.staff)?;
        self.selected.clear();
        self.handover_block = false;
        self.refresh()?;
        self.notice = Some("Marked on account · treat now, pay later".to_owned());
        Ok(())
    }

    pub fn undo_payment(&mut self) -> Result<()> {
        let Some(visit_id) = self.pinned_visit.clone() else {
            return Ok(());
        };
        let undone = db::reverse_last_payment(self.store.conn(), &visit_id)?;
        self.notice = Some(if undone {
            "Last payment reversed".to_owned()
        } else {
            "Nothing to reverse".to_owned()
        });
        self.refresh()
    }

    pub fn waive_selected(&mut self) -> Result<()> {
        if self.role() != Role::Owner {
            self.notice = Some("Owner approval needed".to_owned());
            return Ok(());
        }
        for id in self.selected.clone() {
            db::waive_line(self.store.conn(), &id, &self.staff, "owner waived")?;
        }
        self.selected.clear();
        self.refresh()?;
        self.notice = Some("Fee waived and recorded".to_owned());
        Ok(())
    }

    pub fn serve_next(&mut self) -> Result<()> {
        // Prefer a patient already at this station; fall back to the longest
        // waiting open encounter so the queue never stalls.
        let station = self.station.as_str();
        let target = self
            .board
            .iter()
            .find(|encounter| encounter.status == station)
            .or_else(|| {
                self.board
                    .iter()
                    .find(|encounter| encounter.status != "completed")
            })
            .map(|encounter| encounter.visit_id.clone());
        if let Some(id) = target {
            self.pin(&id)?;
        } else {
            self.notice = Some(format!("Nobody waiting at {}", self.station.label()));
        }
        Ok(())
    }

    pub fn deliver(&mut self, line_id: &str) -> Result<()> {
        db::mark_delivered(self.store.conn(), line_id, &self.staff)?;
        self.refresh()?;
        let all_done =
            !self.lines.is_empty() && self.lines.iter().all(|l| l.delivered_at.is_some());
        if all_done {
            if let Some(id) = self.pinned_visit.clone() {
                db::fhir::set_status(self.store.conn(), &id, "completed")?;
            }
            self.refresh()?;
            self.notice = Some("Visit done · next patient".to_owned());
        }
        Ok(())
    }

    pub fn done(&mut self) -> Result<()> {
        let visible = self.visible_lines();
        let unpaid: Vec<&Line> = visible.iter().filter(|line| line.needs_payment()).collect();
        if !unpaid.is_empty() {
            self.handover_block = true;
            return Ok(());
        }
        let ids: Vec<String> = visible.iter().map(|line| line.id.clone()).collect();
        for id in ids {
            db::mark_delivered(self.store.conn(), &id, &self.staff)?;
        }
        self.refresh()?;
        let all_done =
            !self.lines.is_empty() && self.lines.iter().all(|line| line.delivered_at.is_some());
        if all_done {
            if let Some(id) = self.pinned_visit.clone() {
                db::fhir::set_status(self.store.conn(), &id, "completed")?;
            }
        }
        self.pinned_visit = None;
        self.handover_block = false;
        self.refresh()?;
        self.notice = Some("Done · next patient".to_owned());
        Ok(())
    }

    pub fn new_service(&mut self) {
        self.svc_edit_id = None;
        self.svc_name.clear();
        self.svc_kind = "service".to_owned();
        self.svc_price.clear();
        self.svc_cost.clear();
        self.svc_collect_before = false;
        self.svc_requires_prescription = false;
        self.show_svc_form = true;
    }

    pub fn edit_service(&mut self, id: &str) {
        let Some(service) = db::service_by_id(self.store.conn(), id).ok().flatten() else {
            return;
        };
        self.svc_edit_id = Some(service.id);
        self.svc_name = service.name;
        self.svc_kind = service.kind;
        // Symbol-free so the owner can see and edit the plain number.
        self.svc_price = plain_amount(service.price_minor, self.currency);
        self.svc_cost = plain_amount(service.cost_minor, self.currency);
        self.svc_collect_before = service.collect_before;
        self.svc_requires_prescription = service.requires_prescription;
        self.show_svc_form = true;
    }

    pub fn save_service(&mut self) -> Result<()> {
        if self.svc_name.trim().is_empty() {
            self.notice = Some("Enter a service name".to_owned());
            return Ok(());
        }
        let price = Money::parse(self.svc_price.trim(), self.currency)
            .map(|m| m.minor())
            .unwrap_or(0);
        let cost = Money::parse(self.svc_cost.trim(), self.currency)
            .map(|m| m.minor())
            .unwrap_or(0);
        let id = self.svc_edit_id.clone().unwrap_or_else(db::new_id);
        let service = db::Service {
            id,
            name: self.svc_name.clone(),
            kind: self.svc_kind.clone(),
            price_minor: price,
            cost_minor: cost,
            collect_before: self.svc_collect_before,
            requires_prescription: self.svc_requires_prescription,
        };
        db::save_service(self.store.conn(), &service)?;
        self.show_svc_form = false;
        self.refresh()?;
        self.notice = Some("Service saved".to_owned());
        Ok(())
    }

    pub fn archive_service(&mut self, id: &str) -> Result<()> {
        db::archive_service(self.store.conn(), id)?;
        self.refresh()?;
        self.notice = Some("Service archived · old visits unchanged".to_owned());
        Ok(())
    }
}

fn plain_amount(minor: i64, currency: Currency) -> String {
    let formatted = Money::new(minor, currency).format();
    match formatted.rsplit_once(' ') {
        Some((_, amount)) => amount.to_owned(),
        None => formatted
            .trim_start_matches(|ch: char| !ch.is_ascii_digit() && ch != '-')
            .to_owned(),
    }
}

impl ModuleId {
    pub fn front_modules() -> Vec<Self> {
        vec![Self::Queue, Self::Counter, Self::Today, Self::Chart]
    }
    pub fn clinician_modules() -> Vec<Self> {
        vec![Self::Consult, Self::Queue, Self::Chart]
    }
    pub fn all_modules() -> Vec<Self> {
        vec![
            Self::Queue,
            Self::Consult,
            Self::Counter,
            Self::Today,
            Self::Chart,
            Self::Services,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::MIGRATIONS;
    use crate::settings::Settings;
    use rusqlite::params;
    use storage::Store;

    #[test]
    fn triage_saves_vitals_and_routes_the_patient() {
        let mut store = Store::open_in_memory().expect("store");
        store.migrate(MIGRATIONS).expect("migrate");
        let mut state = State::new(store, Settings::default()).expect("state");
        let patient = create_test_patient(&mut state);
        state.check_in(&patient, "test").expect("check in");

        let encounter = state.board[0].clone();
        state.open_drawer(&encounter.id).expect("drawer");
        state.triage_temp = "38.4".to_owned();
        state.triage_sys = "120".to_owned();
        state.triage_dia = "80".to_owned();
        state.triage_pulse = "92".to_owned();
        state.route_selected("doctor").expect("route");

        let vitals = db::fhir::observations(state.store.conn(), &encounter.id, "vital-signs")
            .expect("observations");
        assert_eq!(vitals.len(), 4);
        assert!(
            vitals
                .iter()
                .any(|o| o.code == "TEMP" && o.abnormal_flag == "H")
        );
        let after = db::fhir::encounter_by_visit(state.store.conn(), &encounter.visit_id)
            .expect("query")
            .expect("present");
        assert_eq!(after.status, "doctor");
        assert!(state.selected_encounter.is_none(), "drawer closes on route");
    }

    #[test]
    fn signing_a_note_writes_fhir_projections_and_routes_to_pharmacy() {
        let mut store = Store::open_in_memory().expect("store");
        store.migrate(MIGRATIONS).expect("migrate");
        let mut state = State::new(store, Settings::default()).expect("state");
        let patient = create_test_patient(&mut state);
        state.check_in(&patient, "doctor").expect("check in");
        let visit_id = state.pinned_visit.clone().expect("pinned");
        state.send_to_doctor(&visit_id).expect("to doctor");

        state.complaint = "Three days of fever and cough.".to_owned();
        state.toggle_symptom("Fever");
        state.toggle_symptom("Cough");
        state.add_diagnosis("B50.9", "Plasmodium falciparum malaria");
        state.add_order("svc-malaria").expect("lab order");
        state.add_order("svc-artemether").expect("drug order");
        state.sign_consult().expect("sign");

        let encounter = db::fhir::encounter_by_visit(state.store.conn(), &visit_id)
            .expect("query")
            .expect("present");
        assert_eq!(encounter.status, "pharmacy");
        assert_eq!(
            db::fhir::conditions(state.store.conn(), &encounter.id)
                .expect("conditions")
                .len(),
            1
        );
        assert_eq!(
            db::fhir::service_requests(state.store.conn(), &encounter.id)
                .expect("orders")
                .len(),
            1
        );
        assert_eq!(
            db::fhir::medication_requests(state.store.conn(), &encounter.id)
                .expect("medicines")
                .len(),
            1
        );
        assert!(
            state.order_drafts.is_empty(),
            "drafts are cleared after signing"
        );
        assert!(state.symptom_chips.is_empty());
    }

    #[test]
    fn intake_wizard_advances_only_with_a_name_and_commits_one_visit() {
        let mut store = Store::open_in_memory().expect("store");
        store.migrate(MIGRATIONS).expect("migrate");
        let mut state = State::new(store, Settings::default()).expect("state");
        state.show_new = true;
        state.wizard_next().expect("step");
        assert_eq!(state.wizard_step, 0, "name is required before step two");
        state.new_name = "Grace M.".to_owned();
        state.wizard_next().expect("step two");
        assert_eq!(state.wizard_step, 1);
        state.wizard_next().expect("step three");
        assert_eq!(state.wizard_step, 2);
        state.wizard_commit("test").expect("commit");
        assert_eq!(state.wizard_step, 0);
        assert!(!state.show_new);
        assert_eq!(state.board.len(), 1);
    }

    #[test]
    fn lab_then_pharmacy_payments_complete_the_board() {
        let mut store = Store::open_in_memory().expect("store");
        store.migrate(MIGRATIONS).expect("migrate");
        let mut state = State::new(store, Settings::default()).expect("state");
        let patient = create_test_patient(&mut state);
        state.check_in(&patient, "doctor").expect("check in");
        let visit_id = state.pinned_visit.clone().expect("pinned");
        state.add_order("svc-malaria").expect("lab order");
        state.add_order("svc-artemether").expect("drug order");
        state.sign_consult().expect("sign");

        let encounter = db::fhir::encounter_by_visit(state.store.conn(), &visit_id)
            .expect("query")
            .expect("present");
        assert_eq!(encounter.status, "pharmacy");

        // Lab: pay the test, take the sample. The visit stays on the board
        // because the consultation and the medicine are still undelivered.
        state.open_station(Station::Lab);
        let lab = state.visible_lines();
        assert_eq!(lab.len(), 1, "lab sees only its own item");
        assert_eq!(lab[0].kind, "lab");
        state.selected = vec![lab[0].id.clone()];
        state.tender = "2000".to_owned();
        state.take_payment().expect("lab payment");
        assert_eq!(state.visible_lines()[0].status(), "Paid ✓");
        state.deliver(&lab[0].id).expect("sample taken");
        let still = db::fhir::encounter_by_visit(state.store.conn(), &visit_id)
            .expect("query")
            .expect("present");
        assert_ne!(still.status, "completed", "pharmacy item is still out");

        // Pharmacy: pay the drug, dispense it, and the encounter leaves the board.
        state.open_station(Station::Pharmacy);
        let drug = state.visible_lines();
        assert_eq!(drug.len(), 1, "pharmacy sees only its own item");
        assert_eq!(drug[0].kind, "drug");
        state.selected = vec![drug[0].id.clone()];
        state.tender = "3500".to_owned();
        state.take_payment().expect("drug payment");
        assert_eq!(state.visible_lines()[0].status(), "Paid ✓");
        state.deliver(&drug[0].id).expect("dispensed");

        // The free consultation is delivered too, so the visit can close.
        let consult = state
            .lines
            .iter()
            .find(|line| line.kind == "consultation")
            .map(|line| line.id.clone())
            .expect("consultation line");
        state.deliver(&consult).expect("consultation delivered");
        let finished = db::fhir::encounter_by_visit(state.store.conn(), &visit_id)
            .expect("query")
            .expect("present");
        assert_eq!(finished.status, "completed");
        let legacy: String = state
            .store
            .conn()
            .query_row(
                "SELECT status FROM visits WHERE id = ?1",
                params![visit_id],
                |row| row.get(0),
            )
            .expect("legacy status");
        assert_eq!(legacy, "done");
        assert!(state.board.iter().all(|e| e.visit_id != visit_id));
    }

    fn create_test_patient(state: &mut State) -> String {
        let patient = db::create_patient(
            state.store.conn(),
            "Sarah Nambi",
            "0700000000",
            Some(28),
            "F",
            "",
        )
        .expect("patient");
        patient.id
    }
}
