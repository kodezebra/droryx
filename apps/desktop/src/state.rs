use crate::db::fhir::{Encounter, Observation, ServiceRequest};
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
    Lab,
    Pharmacy,
    Counter,
    Today,
    Chart,
    Services,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Front,
    Clinician,
    Lab,
    Pharmacy,
    Owner,
}

impl Role {
    pub const ALL: [Role; 5] = [
        Role::Front,
        Role::Clinician,
        Role::Lab,
        Role::Pharmacy,
        Role::Owner,
    ];

    /// The value stored in `staff.role` / `staff_hats.role`. Stable: it is in
    /// a shipped migration.
    pub fn key(self) -> &'static str {
        match self {
            Role::Front => "front",
            Role::Clinician => "clinician",
            Role::Lab => "lab",
            Role::Pharmacy => "pharmacy",
            Role::Owner => "owner",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Role::ALL.into_iter().find(|role| role.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            Role::Front => "Front desk",
            Role::Clinician => "Clinician",
            Role::Lab => "Lab",
            Role::Pharmacy => "Pharmacy",
            Role::Owner => "Owner",
        }
    }

    /// Hats that ever see money. Putting one on asks for the PIN again.
    pub fn is_money(self) -> bool {
        matches!(self, Role::Front | Role::Owner)
    }

    /// How long the current hat waits before locking itself. The owner is
    /// trusted with the back office; everyone else locks sooner.
    pub fn idle_timeout(self) -> std::time::Duration {
        match self {
            Role::Owner => std::time::Duration::from_secs(15 * 60),
            _ => std::time::Duration::from_secs(5 * 60),
        }
    }
}

/// Who is signed in, and which of their hats is on. `hats[0]`-ordering is the
/// stored order (primary first); `hat` is the one currently worn.
#[derive(Clone, Debug)]
pub struct Session {
    pub user_id: String,
    pub name: String,
    pub hat: Role,
    pub hats: Vec<Role>,
}

impl Session {
    pub fn from_user(user: &crate::db::User) -> Self {
        Self {
            user_id: user.id.clone(),
            name: user.name.clone(),
            hat: user.role,
            hats: user.hats.clone(),
        }
    }
}

/// The lock screen: the person picked, and the secret being typed.
#[derive(Default)]
pub struct SignIn {
    pub user_id: Option<String>,
    pub secret: String,
    pub error: Option<String>,
    pub locked_until: Option<i64>,
    pub focus: bool,
}

/// First-run setup: the one account that can create the others.
pub struct Setup {
    pub name: String,
    pub password: String,
    pub confirm: String,
    pub error: Option<String>,
    /// The recovery code, once the owner exists and until it is acknowledged.
    /// While this is set the workspace stays hidden.
    pub code: Option<String>,
    pub focus: bool,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            name: String::new(),
            password: String::new(),
            confirm: String::new(),
            error: None,
            code: None,
            focus: true,
        }
    }
}

/// The forgotten-owner-password flow.
#[derive(Default)]
pub struct Recovery {
    pub code: String,
    pub password: String,
    pub confirm: String,
    pub error: Option<String>,
    /// The replacement code, shown before the way back to the lock screen.
    pub new_code: Option<String>,
}

/// A fee waiver waiting for the owner to approve it in place.
pub struct Override {
    pub user_id: Option<String>,
    pub secret: String,
    pub error: Option<String>,
    pub focus: bool,
}

/// A switch to one of the signed-in person's money hats, waiting for their
/// PIN to be re-entered.
pub struct HatSwitch {
    pub target: Role,
    pub secret: String,
    pub error: Option<String>,
    pub focus: bool,
}

/// The "add a person" form in Settings. Hats exclude Owner: there is one
/// owner account, created at setup, and it is never delegated.
#[derive(Clone, Debug)]
pub struct StaffDraft {
    pub name: String,
    pub hats: Vec<Role>,
    pub primary: Role,
    pub error: Option<String>,
}

impl Default for StaffDraft {
    fn default() -> Self {
        Self {
            name: String::new(),
            hats: vec![Role::Front],
            primary: Role::Front,
            error: None,
        }
    }
}

/// A freshly generated PIN, waiting to be read off and handed over. Only the
/// hash is stored, so this is the one moment the digits exist in the clear.
pub struct NewPin {
    pub name: String,
    pub pin: String,
}

/// A PIN being replaced for one account. Inline under the staff list.
pub struct ResetPin {
    pub user_id: String,
    pub error: Option<String>,
}

/// Editing one person's hats inline in the staff list.
#[derive(Clone, Debug)]
pub struct HatsDraft {
    pub user_id: String,
    pub hats: Vec<Role>,
    pub primary: Role,
    pub error: Option<String>,
}

/// The owner changing their own password.
#[derive(Default)]
pub struct PasswordDraft {
    pub password: String,
    pub confirm: String,
    pub error: Option<String>,
}

impl PasswordDraft {
    pub fn clear(&mut self) {
        self.password.clear();
        self.confirm.clear();
        self.error = None;
    }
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

/// The uncommitted consultation, encoded into `consult_drafts.payload_json`.
/// It is a private, escaped line format rather than JSON so the app keeps its
/// dependency set unchanged and the stored blob stays trivially inspectable.
struct ConsultPayload {
    complaint: String,
    plan: String,
    bp: String,
    pulse: String,
    temperature: String,
    symptoms: Vec<String>,
    diagnoses: Vec<(String, String)>,
    orders: Vec<OrderDraft>,
    committed: Vec<String>,
}

fn escape_field(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\n', "\\n")
}

fn unescape_field(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('\\') => out.push('\\'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

fn encode_consult(payload: &ConsultPayload) -> String {
    let mut rows = Vec::new();
    for (key, value) in [
        ("complaint", &payload.complaint),
        ("plan", &payload.plan),
        ("bp", &payload.bp),
        ("pulse", &payload.pulse),
        ("temperature", &payload.temperature),
    ] {
        rows.push(format!("{key}\t{}", escape_field(value)));
    }
    for symptom in &payload.symptoms {
        rows.push(format!("symptom\t{}", escape_field(symptom)));
    }
    for (code, description) in &payload.diagnoses {
        rows.push(format!(
            "diagnosis\t{}\t{}",
            escape_field(code),
            escape_field(description)
        ));
    }
    for order in &payload.orders {
        rows.push(format!(
            "order\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            escape_field(&order.service_id),
            escape_field(&order.name),
            escape_field(&order.kind),
            escape_field(&order.dose),
            escape_field(&order.frequency),
            order.days,
            order.quantity
        ));
    }
    for service_id in &payload.committed {
        rows.push(format!("committed\t{}", escape_field(service_id)));
    }
    rows.join("\n")
}

fn decode_consult(payload: &str) -> ConsultPayload {
    let mut out = ConsultPayload {
        complaint: String::new(),
        plan: String::new(),
        bp: String::new(),
        pulse: String::new(),
        temperature: String::new(),
        symptoms: Vec::new(),
        diagnoses: Vec::new(),
        orders: Vec::new(),
        committed: Vec::new(),
    };
    for row in payload.split('\n') {
        let fields: Vec<&str> = row.split('\t').collect();
        match fields.first().copied() {
            Some("complaint") => out.complaint = unescape_field(fields.get(1).unwrap_or(&"")),
            Some("plan") => out.plan = unescape_field(fields.get(1).unwrap_or(&"")),
            Some("bp") => out.bp = unescape_field(fields.get(1).unwrap_or(&"")),
            Some("pulse") => out.pulse = unescape_field(fields.get(1).unwrap_or(&"")),
            Some("temperature") => out.temperature = unescape_field(fields.get(1).unwrap_or(&"")),
            Some("symptom") => out
                .symptoms
                .push(unescape_field(fields.get(1).unwrap_or(&""))),
            Some("diagnosis") => out.diagnoses.push((
                unescape_field(fields.get(1).unwrap_or(&"")),
                unescape_field(fields.get(2).unwrap_or(&"")),
            )),
            Some("order") if fields.len() >= 8 => out.orders.push(OrderDraft {
                service_id: unescape_field(fields[1]),
                name: unescape_field(fields[2]),
                kind: unescape_field(fields[3]),
                dose: unescape_field(fields[4]),
                frequency: unescape_field(fields[5]),
                days: fields[6].parse().unwrap_or(0),
                quantity: fields[7].parse().unwrap_or(0),
            }),
            Some("committed") => out
                .committed
                .push(unescape_field(fields.get(1).unwrap_or(&""))),
            _ => {}
        }
    }
    out
}

/// A reasonable unit for a known test. The lab can always overwrite it.
pub fn unit_hint(name: &str) -> String {
    let name = name.to_lowercase();
    if name.contains("haemoglobin") || name.contains("hemoglobin") || name.contains("hgb") {
        "g/dL".to_owned()
    } else if name.contains("glucose") {
        "mmol/L".to_owned()
    } else if name.contains("wbc") || name.contains("white cell") {
        "10^9/L".to_owned()
    } else if name.contains("platelet") {
        "/µL".to_owned()
    } else {
        String::new()
    }
}

/// Tests whose result is a word, not a number. The entry form offers
/// Positive/Negative buttons for these so a negative is never typed as "-".
pub fn qualitative_test(name: &str) -> bool {
    let name = name.to_lowercase();
    [
        "malaria",
        "hiv",
        "hepatitis",
        "pregnan",
        "rdt",
        "rapid",
        "dipstick",
    ]
    .iter()
    .any(|key| name.contains(key))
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
    Settings,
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
            Self::Settings => "Settings",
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
            Self::Settings => "settings",
        }
    }

    pub fn module(self) -> ModuleId {
        match self {
            Self::Lobby | Self::Triage => ModuleId::Queue,
            Self::Doctor => ModuleId::Consult,
            Self::Lab => ModuleId::Lab,
            Self::Pharmacy => ModuleId::Pharmacy,
            Self::Counter => ModuleId::Counter,
            Self::Today => ModuleId::Today,
            Self::Chart => ModuleId::Chart,
            Self::Services => ModuleId::Services,
            Self::Settings => ModuleId::Settings,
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
            Role::Clinician => vec![
                Self::Lobby,
                Self::Doctor,
                Self::Lab,
                Self::Pharmacy,
                Self::Chart,
            ],
            Role::Lab => vec![Self::Lobby, Self::Lab, Self::Chart],
            Role::Pharmacy => vec![Self::Lobby, Self::Pharmacy, Self::Chart],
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
                Self::Settings,
            ],
        }
    }
}

pub struct State {
    pub store: Store,
    pub settings: Settings,
    /// The owner edited the printed letterhead; the shell writes settings.json
    /// at the end of the frame instead of on every keystroke inside a module.
    pub settings_dirty: bool,
    pub currency: Currency,
    pub theme: Theme,
    pub theme_dirty: bool,
    pub zoom: f32,
    pub zoom_dirty: bool,
    /// Sign-in session and lock-screen state. `None` means locked: the shell
    /// draws the lock screen and no workspace chrome at all.
    pub session: Option<Session>,
    pub users: Vec<crate::db::User>,
    pub sign_in: SignIn,
    pub setup: Setup,
    pub recovery: Option<Recovery>,
    pub override_request: Option<Override>,
    pub hat_switch: Option<HatSwitch>,
    pub elevated_until: Option<std::time::Instant>,
    pub elevated_by: Option<(String, String, String)>,
    pub last_activity: std::time::Instant,
    pub staff_draft: StaffDraft,
    pub staff_reset: Option<ResetPin>,
    pub hats_draft: Option<HatsDraft>,
    pub new_pin: Option<NewPin>,
    pub owner_password: PasswordDraft,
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
    pub svc_no_charge: bool,
    pub svc_suggest: Option<String>,
    pub svc_suggest_query: String,
    pub svc_suggest_scope: Option<String>,
    pub svc_suggest_limit: usize,
    pub svc_suggest_expanded: bool,
    pub svc_list_query: String,
    pub svc_list_limit: usize,
    pub svc_jump_to_form: bool,
    pub svc_cost: String,
    pub svc_collect_before: bool,
    pub svc_requires_prescription: bool,
    /// Stock-lite form fields. Blank means not tracked / no expiry; the
    /// expiry is typed as an ISO date (`YYYY-MM-DD`).
    pub svc_stock: String,
    pub svc_expiry: String,

    pub terminology: crate::db::terminology::TerminologyStore,
    pub dx_query: String,
    pub dx_dept: Option<String>,
    pub dx_hits: Vec<crate::db::terminology::DiagnosisHit>,
    pub dx_selected: Option<crate::db::terminology::DiagnosisHit>,
    pub dx_bundles: Vec<crate::db::terminology::OrderBundle>,

    // Form drafts. Plain Strings: this app is used by non-tech staff, so every
    // field is a word they can edit, never a typed domain object.
    pub new_name: String,
    pub new_phone: String,
    pub new_age: String,
    pub new_sex: String,
    pub new_allergies: String,
    /// Structured allergy entry: type-ahead over the canonical vocabulary.
    /// `new_allergies` stays the persisted comma-joined string, so existing
    /// patient rows and every allergy badge need no schema change.
    pub allergy_query: String,
    pub allergy_hits: Vec<crate::db::terminology::AllergenHit>,
    pub selected_allergens: Vec<crate::db::terminology::AllergenHit>,
    pub allergy_other: String,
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

    // Doctor screen tab: 0 Today, 1 Past, 2 Labs, 3 Meds. Drafts are plain
    // strings and small vectors; domain rows are written only when signed.
    pub chart_tab: usize,
    pub symptom_chips: Vec<String>,
    pub diagnosis_query: String,
    pub lab_scope: Option<String>,
    pub diagnoses: Vec<(String, String)>,
    pub order_query: String,
    pub order_drafts: Vec<OrderDraft>,
    pub wizard_step: usize,

    // Lab results and the held consultation. The draft lives in SQLite so a
    // doctor can close the app while the sample runs; these fields only mirror
    // the form that is being edited right now.
    pub lab_requests: Vec<ServiceRequest>,
    pub abnormal_result: Option<Observation>,
    pub lab_result_line: Option<String>,
    pub lab_result_value: String,
    pub lab_result_unit: String,
    pub lab_result_flag: String,
    pub draft_id: Option<String>,
    pub committed_orders: Vec<String>,
    /// Quantity to give, keyed by line id. Plain strings like every other
    /// draft in this form-driven app; parsed only when "Give medicine" is hit.
    pub give_drafts: std::collections::HashMap<String, String>,

    // LAN sync. The service owns its own connection and reports status through
    // a channel; nothing here blocks a frame on the network.
    pub db_path: std::path::PathBuf,
    pub sync_service: crate::sync::Service,
    pub sync_status: crate::sync::Status,
    pub sync_applied_seen: u64,
    /// Peer ids from the last tick; a change wakes the sync worker at once.
    pub sync_peer_ids_seen: Option<Vec<String>>,
    pub sync_listener: Option<crate::lan::Listener>,
    pub sync_listener_key: Option<(bool, String, u16, String)>,
    pub sync_peers: Vec<crate::db::SyncPeer>,
    pub sync_peer_draft: crate::sync::PeerDraft,
    /// A pairing handshake is with the worker (it holds the network thread).
    pub sync_pairing: bool,
    /// The manual address+code fallback, collapsed until asked for.
    pub sync_show_manual: bool,
    /// A nearby PC whose inline code entry is open: (name, host).
    pub sync_pair_for: Option<(String, String)>,
    pub firewall: crate::firewall::Service,
    pub firewall_allow_requested: bool,
    pub discovery: crate::discovery::Service,
}

impl State {
    pub fn new(store: Store, mut settings: Settings, db_path: std::path::PathBuf) -> Result<Self> {
        let token_changed = settings.sync.ensure_token();
        crate::db::sync::ensure_device_id(store.conn())?;
        let mut sync_service = crate::sync::Service::new(db_path.clone());
        sync_service.set_enabled(settings.sync.enabled);
        let currency = settings.currency();
        let theme = settings.theme();
        let zoom = settings.zoom();
        let terminology = {
            let hot = std::path::Path::new("terminology.db");
            let cold = std::path::Path::new("terminology_cold.db");
            if hot.exists() {
                crate::db::terminology::TerminologyStore::open(hot, Some(cold))?
            } else {
                crate::db::terminology::TerminologyStore::open_in_memory_seeded()?
            }
        };
        let dx_hits = terminology.search_diagnoses("", None).unwrap_or_default();
        let users = crate::db::staff::users(store.conn());
        let mut state = Self {
            store,
            settings,
            settings_dirty: token_changed,
            currency,
            theme,
            theme_dirty: false,
            zoom,
            zoom_dirty: false,
            session: None,
            users,
            sign_in: SignIn::default(),
            setup: Setup::default(),
            recovery: None,
            override_request: None,
            hat_switch: None,
            elevated_until: None,
            elevated_by: None,
            last_activity: std::time::Instant::now(),
            staff_draft: StaffDraft::default(),
            staff_reset: None,
            hats_draft: None,
            new_pin: None,
            owner_password: PasswordDraft::default(),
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
            svc_no_charge: false,
            svc_suggest: None,
            svc_suggest_query: String::new(),
            svc_suggest_scope: None,
            svc_suggest_limit: 10,
            svc_suggest_expanded: false,
            svc_list_query: String::new(),
            svc_list_limit: 10,
            svc_jump_to_form: false,
            terminology,
            dx_query: String::new(),
            dx_dept: None,
            dx_hits,
            dx_selected: None,
            dx_bundles: Vec::new(),
            svc_cost: String::new(),
            svc_collect_before: false,
            svc_requires_prescription: false,
            svc_stock: String::new(),
            svc_expiry: String::new(),
            new_name: String::new(),
            new_phone: String::new(),
            new_age: String::new(),
            new_sex: String::new(),
            new_allergies: String::new(),
            allergy_query: String::new(),
            allergy_hits: Vec::new(),
            selected_allergens: Vec::new(),
            allergy_other: String::new(),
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
            lab_scope: None,
            diagnoses: Vec::new(),
            order_query: String::new(),
            order_drafts: Vec::new(),
            wizard_step: 0,
            lab_requests: Vec::new(),
            abnormal_result: None,
            lab_result_line: None,
            lab_result_value: String::new(),
            lab_result_unit: String::new(),
            lab_result_flag: String::new(),
            draft_id: None,
            committed_orders: Vec::new(),
            give_drafts: std::collections::HashMap::new(),
            db_path,
            sync_service,
            sync_status: crate::sync::Status::default(),
            sync_applied_seen: 0,
            sync_peer_ids_seen: None,
            sync_listener: None,
            sync_listener_key: None,
            sync_peers: Vec::new(),
            sync_peer_draft: crate::sync::PeerDraft {
                port: crate::sync::config::DEFAULT_PORT.to_string(),
                ..crate::sync::PeerDraft::default()
            },
            sync_pairing: false,
            sync_show_manual: false,
            sync_pair_for: None,
            firewall: crate::firewall::Service::new(),
            firewall_allow_requested: false,
            discovery: crate::discovery::Service::new(),
        };
        state.refresh()?;
        Ok(state)
    }

    pub fn role(&self) -> Role {
        self.session.as_ref().map_or(Role::Front, |s| s.hat)
    }

    /// The signed-in name, or the seeded front-desk default before sign-in
    /// (tests and the locked screen never write clinical rows).
    pub fn author_name(&self) -> String {
        self.session
            .as_ref()
            .map_or_else(|| "Mary".to_owned(), |s| s.name.clone())
    }

    /// The audit snapshot every append-only row carries: person id, name at
    /// the time, and the hat worn for this action.
    pub fn author_snapshot(&self) -> (String, String, String) {
        match &self.session {
            Some(s) => (s.user_id.clone(), s.name.clone(), s.hat.key().to_owned()),
            None => (
                String::new(),
                "Mary".to_owned(),
                Role::Front.key().to_owned(),
            ),
        }
    }

    /// Whether the workspace is hidden behind the lock screen. Also true
    /// while the one-time recovery code is on screen.
    pub fn locked(&self) -> bool {
        self.session.is_none() || self.setup.code.is_some()
    }

    /// True until the owner account has a credential (first-run setup).
    pub fn owner_set_up(&self) -> bool {
        crate::db::staff::owner(self.store.conn()).is_some_and(|owner| owner.credential.is_some())
    }

    fn reload_users(&mut self) {
        self.users = crate::db::staff::users(self.store.conn());
    }

    /// Lock the clinic now. The pinned patient and the persisted consult
    /// draft survive (they are in the database); unsaved form drafts and
    /// anything showing money close.
    pub fn lock(&mut self) {
        self.session = None;
        self.elevated_until = None;
        self.elevated_by = None;
        self.override_request = None;
        self.hat_switch = None;
        self.selected_encounter = None;
        self.order_drafts.clear();
        self.give_drafts.clear();
        self.show_new = false;
        self.show_svc_form = false;
        self.svc_edit_id = None;
        self.notice = None;
        self.sign_in = SignIn::default();
        self.recovery = None;
        self.staff_reset = None;
        self.hats_draft = None;
        self.owner_password.clear();
    }

    pub fn note_activity(&mut self, active: bool) {
        if active {
            self.last_activity = std::time::Instant::now();
        }
    }

    pub fn idle_tick(&mut self) {
        let Some(session) = &self.session else {
            return;
        };
        if self.last_activity.elapsed() >= session.hat.idle_timeout() {
            self.lock();
        }
    }

    /// Pick a person on the lock screen, and read their lockout.
    pub fn choose_user(&mut self, user_id: &str) {
        self.sign_in.user_id = Some(user_id.to_owned());
        self.sign_in.secret.clear();
        self.sign_in.error = None;
        self.sign_in.locked_until = crate::auth::locked_for(self.store.conn(), user_id)
            .map(|s| crate::auth::unix_now() + s as i64);
        self.sign_in.focus = true;
    }

    fn selected_user(&self) -> Option<crate::db::User> {
        let id = self.sign_in.user_id.as_deref()?;
        self.users.iter().find(|user| user.id == id).cloned()
    }

    pub fn selected_kind(&self) -> Option<crate::auth::CredentialKind> {
        self.selected_user().map(|user| user.kind)
    }

    /// Check the secret and open the workspace on the person's primary hat.
    pub fn sign_in(&mut self) {
        let Some(user) = self.selected_user() else {
            return;
        };
        let secret = self.sign_in.secret.clone();
        match crate::auth::attempt(self.store.conn(), &user, &secret) {
            Ok(()) => {
                self.session = Some(Session::from_user(&user));
                self.sign_in = SignIn::default();
                self.recovery = None;
                self.last_activity = std::time::Instant::now();
                self.set_modules_for_role();
                if let Err(e) = self.refresh() {
                    self.notice = Some(e.to_string());
                }
            }
            Err(denied) => {
                self.sign_in.secret.clear();
                self.sign_in.focus = true;
                self.sign_in.error = Some(denied.message(&user));
                self.sign_in.locked_until = crate::auth::locked_for(self.store.conn(), &user.id)
                    .map(|s| crate::auth::unix_now() + s as i64);
            }
        }
    }

    /// Create the owner credential on a fresh install (the seeded owner row
    /// takes the name and password) and mint the one-time recovery code.
    pub fn create_owner(&mut self) {
        let name = self.setup.name.trim().to_owned();
        let password = self.setup.password.clone();
        if name.is_empty() {
            return self.setup_error("The owner needs a name.");
        }
        if let Err(message) = crate::auth::CredentialKind::Password.validate(&password) {
            return self.setup_error(message);
        }
        if password != self.setup.confirm {
            return self.setup_error("The two passwords do not match.");
        }
        let credential = match crate::auth::hash(&password) {
            Ok(c) => c,
            Err(_) => return self.setup_error("Could not store that password. Try again."),
        };
        let Some(owner) = crate::db::staff::owner(self.store.conn()) else {
            return self.setup_error("Could not create the owner account.");
        };
        if crate::db::staff::setup_owner(self.store.conn(), &owner.id, &name, &credential).is_err()
        {
            return self.setup_error("Could not create the owner account.");
        }
        let code = crate::auth::new_recovery_code();
        if self.store_recovery_code(&code).is_err() {
            return self.setup_error("Could not store the recovery code. Try again.");
        }
        self.reload_users();
        let user = self
            .users
            .iter()
            .find(|u| u.id == owner.id)
            .cloned()
            .unwrap_or(owner);
        self.session = Some(Session::from_user(&user));
        self.setup.password.clear();
        self.setup.confirm.clear();
        self.setup.error = None;
        self.setup.code = Some(code);
        self.last_activity = std::time::Instant::now();
        self.set_modules_for_role();
    }

    /// The operator has written the code down; the workspace can appear.
    pub fn acknowledge_code(&mut self) {
        self.setup = Setup::default();
        self.notice = Some("Clinic ready. Add your staff in Settings.".to_owned());
    }

    fn store_recovery_code(&self, code: &str) -> anyhow::Result<()> {
        let credential = crate::auth::hash(&crate::auth::normalise_code(code))?;
        crate::db::sync::set_meta(self.store.conn(), crate::auth::RECOVERY_KEY, &credential)
    }

    pub fn start_recovery(&mut self) {
        self.sign_in.error = None;
        self.recovery = Some(Recovery::default());
    }

    /// Trade the one-time code for a new owner password, then rotate it.
    pub fn recover(&mut self) {
        let Some(draft) = self.recovery.as_ref() else {
            return;
        };
        let code = crate::auth::normalise_code(&draft.code);
        let password = draft.password.clone();
        let confirm = draft.confirm.clone();
        let Some(stored) = crate::db::sync::meta(self.store.conn(), crate::auth::RECOVERY_KEY)
        else {
            return self.recovery_error("This clinic has no recovery code. Use the password.");
        };
        if !crate::auth::verify(&code, &stored) {
            return self.recovery_error("That recovery code is not right.");
        }
        if let Err(message) = crate::auth::CredentialKind::Password.validate(&password) {
            return self.recovery_error(message);
        }
        if password != confirm {
            return self.recovery_error("The two passwords do not match.");
        }
        let Some(owner) = crate::db::staff::owner(self.store.conn()) else {
            return self.recovery_error("There is no owner account on this clinic.");
        };
        let credential = match crate::auth::hash(&password) {
            Ok(c) => c,
            Err(_) => return self.recovery_error("Could not store that password. Try again."),
        };
        if crate::db::staff::set_user_credential(self.store.conn(), &owner.id, &credential).is_err()
        {
            return self.recovery_error("Could not store that password. Try again.");
        }
        crate::db::staff::clear_attempts(self.store.conn(), &owner.id);
        let new_code = crate::auth::new_recovery_code();
        if self.store_recovery_code(&new_code).is_err() {
            return self.recovery_error("The password changed, but the code did not.");
        }
        self.reload_users();
        if let Some(draft) = self.recovery.as_mut() {
            draft.code.clear();
            draft.password.clear();
            draft.confirm.clear();
            draft.error = None;
            draft.new_code = Some(new_code);
        }
    }

    pub fn finish_recovery(&mut self) {
        self.recovery = None;
        self.sign_in = SignIn::default();
        self.sign_in.focus = true;
    }

    /// Put on another of this person's hats. Money hats ask for the PIN
    /// again; clinical hats are one tap. Unsaved form drafts close either
    /// way; the pinned patient stays.
    pub fn switch_hat(&mut self, target: Role) {
        if target == self.role() {
            return;
        }
        if target.is_money() {
            self.hat_switch = Some(HatSwitch {
                target,
                secret: String::new(),
                error: None,
                focus: true,
            });
        } else {
            self.apply_hat_switch(target);
        }
    }

    pub fn approve_hat_switch(&mut self) {
        let Some(request) = self.hat_switch.as_ref() else {
            return;
        };
        let target = request.target;
        let secret = request.secret.clone();
        let Some(session) = self.session.clone() else {
            self.hat_switch = None;
            return;
        };
        let Some(user) = self.users.iter().find(|u| u.id == session.user_id).cloned() else {
            self.hat_switch = None;
            return;
        };
        match crate::auth::attempt(self.store.conn(), &user, &secret) {
            Ok(()) => {
                self.hat_switch = None;
                self.apply_hat_switch(target);
            }
            Err(denied) => {
                if let Some(request) = self.hat_switch.as_mut() {
                    request.secret.clear();
                    request.error = Some(denied.message(&user));
                    request.focus = true;
                }
            }
        }
    }

    fn apply_hat_switch(&mut self, target: Role) {
        if let Some(session) = &mut self.session {
            session.hat = target;
        }
        self.order_drafts.clear();
        self.give_drafts.clear();
        self.show_new = false;
        self.show_svc_form = false;
        self.svc_edit_id = None;
        self.last_activity = std::time::Instant::now();
        self.set_modules_for_role();
        if let Err(e) = self.refresh() {
            self.notice = Some(e.to_string());
        }
    }

    /// Whether a fee may be waived now: wearing the Owner hat, or approved
    /// by the owner within the last minute.
    pub fn permits_waive(&self) -> bool {
        if self.role() == Role::Owner {
            return true;
        }
        self.elevated_until
            .is_some_and(|until| until > std::time::Instant::now())
    }

    pub fn ask_override(&mut self) {
        self.notice = None;
        self.override_request = Some(Override {
            user_id: None,
            secret: String::new(),
            error: None,
            focus: true,
        });
    }

    /// Check the owner's secret, open the one-minute window and waive.
    pub fn approve_override(&mut self) {
        let Some(request) = self.override_request.as_ref() else {
            return;
        };
        let user_id = request.user_id.clone();
        let secret = request.secret.clone();
        let Some(user) = user_id.and_then(|id| self.users.iter().find(|u| u.id == id).cloned())
        else {
            return self.override_error("Choose who is approving.");
        };
        if !user.hats.contains(&Role::Owner) {
            return self.override_error(format!("{} cannot waive a fee.", user.name));
        }
        match crate::auth::attempt(self.store.conn(), &user, &secret) {
            Ok(()) => {
                let approver = (
                    user.id.clone(),
                    user.name.clone(),
                    Role::Owner.key().to_owned(),
                );
                self.elevated_until =
                    Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
                self.elevated_by = Some(approver.clone());
                self.override_request = None;
                self.last_activity = std::time::Instant::now();
                self.notice = Some(format!("{} approved waiving (one minute).", approver.1));
                if let Err(e) = self.do_waive(&approver) {
                    self.notice = Some(e.to_string());
                }
            }
            Err(denied) => self.override_error(denied.message(&user)),
        }
    }

    fn do_waive(&mut self, approver: &(String, String, String)) -> Result<()> {
        for id in self.selected.clone() {
            db::waive_line(
                self.store.conn(),
                &id,
                &approver.1,
                &approver.0,
                &approver.2,
                "owner waived",
            )?;
        }
        self.selected.clear();
        self.refresh()?;
        self.notice = Some("Fee waived and recorded".to_owned());
        Ok(())
    }

    /// Add a person with their hats. The PIN is generated, not typed, and
    /// shown once (POS rule: an invented PIN is a birthday or 123456).
    pub fn add_staff(&mut self) {
        let name = self.staff_draft.name.trim().to_owned();
        let hats = self.staff_draft.hats.clone();
        let primary = self.staff_draft.primary;
        if name.is_empty() {
            return self.staff_error("A person needs a name.");
        }
        if hats.is_empty() {
            return self.staff_error("Give the person at least one hat.");
        }
        if hats.contains(&Role::Owner) {
            return self.staff_error("There is one owner account, created at setup.");
        }
        if self
            .users
            .iter()
            .any(|u| u.name.eq_ignore_ascii_case(&name))
        {
            return self.staff_error("Someone with that name already works here.");
        }
        let pin = crate::auth::generate_pin();
        let credential = match crate::auth::hash(&pin) {
            Ok(c) => c,
            Err(_) => return self.staff_error("Could not store that PIN. Try again."),
        };
        match crate::db::staff::insert_user(
            self.store.conn(),
            &name,
            &hats,
            primary,
            Role::Front.credential_kind(),
            &credential,
        ) {
            Ok(_) => {
                self.reload_users();
                self.staff_draft = StaffDraft::default();
                self.new_pin = Some(NewPin { name, pin });
            }
            Err(_) => self.staff_error("Could not add that person."),
        }
    }

    pub fn set_staff_active(&mut self, id: &str, active: bool) {
        match crate::db::staff::set_user_active(self.store.conn(), id, active) {
            Ok(()) => {
                self.reload_users();
                if !active && self.session.as_ref().is_some_and(|s| s.user_id == id) {
                    self.lock();
                }
            }
            Err(e) => self.notice = Some(format!("Could not change that account: {e}")),
        }
    }

    pub fn start_reset_pin(&mut self, id: &str) {
        self.staff_reset = Some(ResetPin {
            user_id: id.to_owned(),
            error: None,
        });
    }

    /// Replace one account's PIN with a fresh generated one, shown once.
    pub fn reset_pin(&mut self) {
        let Some(draft) = self.staff_reset.as_ref() else {
            return;
        };
        let id = draft.user_id.clone();
        let name = self
            .users
            .iter()
            .find(|u| u.id == id)
            .map(|u| u.name.clone())
            .unwrap_or_else(|| "the person".to_owned());
        let pin = crate::auth::generate_pin();
        let credential = match crate::auth::hash(&pin) {
            Ok(c) => c,
            Err(_) => return self.reset_error("Could not store that PIN. Try again."),
        };
        match crate::db::staff::set_user_credential(self.store.conn(), &id, &credential) {
            Ok(()) => {
                crate::db::staff::clear_attempts(self.store.conn(), &id);
                self.staff_reset = None;
                self.reload_users();
                self.new_pin = Some(NewPin { name, pin });
            }
            Err(_) => self.reset_error("Could not store that PIN. Try again."),
        }
    }

    /// Open the hats editor under one account. The owner account has no
    /// editor: its one hat is the account.
    pub fn start_edit_hats(&mut self, id: &str) {
        let Some(user) = self.users.iter().find(|u| u.id == id).cloned() else {
            return;
        };
        self.hats_draft = Some(HatsDraft {
            user_id: id.to_owned(),
            hats: user.hats.clone(),
            primary: user.role,
            error: None,
        });
    }

    pub fn save_hats(&mut self) {
        let Some(draft) = self.hats_draft.clone() else {
            return;
        };
        if draft.hats.is_empty() {
            return self.hats_error("A person needs at least one hat.");
        }
        if draft.hats.contains(&Role::Owner) {
            return self.hats_error("There is one owner account, created at setup.");
        }
        match crate::db::staff::set_user_hats(
            self.store.conn(),
            &draft.user_id,
            &draft.hats,
            draft.primary,
        ) {
            Ok(()) => {
                self.hats_draft = None;
                self.reload_users();
                // If the edited person is signed in, their available hats
                // change now; a hat they no longer hold cannot stay on.
                let edited = draft.user_id.clone();
                if let Some(session) = &mut self.session {
                    if session.user_id == edited {
                        session.hats = draft.hats.clone();
                        if !draft.hats.contains(&session.hat) {
                            session.hat = draft.primary;
                        }
                    }
                }
                self.set_modules_for_role();
            }
            Err(_) => self.hats_error("Could not save those hats."),
        }
    }

    /// The owner changing their own password. No current-password field:
    /// reaching Settings already means being signed in.
    pub fn change_owner_password(&mut self) {
        let password = self.owner_password.password.clone();
        if let Err(message) = crate::auth::CredentialKind::Password.validate(&password) {
            return self.owner_password_error(message);
        }
        if password != self.owner_password.confirm {
            return self.owner_password_error("The two passwords do not match.");
        }
        let Some(owner) = crate::db::staff::owner(self.store.conn()) else {
            return self.owner_password_error("There is no owner account on this clinic.");
        };
        let credential = match crate::auth::hash(&password) {
            Ok(c) => c,
            Err(_) => {
                return self.owner_password_error("Could not store that password. Try again.");
            }
        };
        match crate::db::staff::set_user_credential(self.store.conn(), &owner.id, &credential) {
            Ok(()) => {
                self.reload_users();
                self.owner_password.clear();
                self.notice = Some("Owner password changed.".to_owned());
            }
            Err(_) => self.owner_password_error("Could not store that password. Try again."),
        }
    }

    fn setup_error(&mut self, message: &str) {
        self.setup.error = Some(message.to_owned());
    }

    fn recovery_error(&mut self, message: &str) {
        if let Some(draft) = self.recovery.as_mut() {
            draft.error = Some(message.to_owned());
        }
    }

    fn override_error(&mut self, message: impl Into<String>) {
        if let Some(request) = self.override_request.as_mut() {
            request.error = Some(message.into());
        }
    }

    fn staff_error(&mut self, message: &str) {
        self.staff_draft.error = Some(message.to_owned());
    }

    fn reset_error(&mut self, message: &str) {
        if let Some(draft) = self.staff_reset.as_mut() {
            draft.error = Some(message.to_owned());
        }
    }

    fn hats_error(&mut self, message: &str) {
        if let Some(draft) = self.hats_draft.as_mut() {
            draft.error = Some(message.to_owned());
        }
    }

    fn owner_password_error(&mut self, message: &str) {
        self.owner_password.error = Some(message.to_owned());
    }

    /// Test helper: wear a hat directly, no sign-in dance.
    #[cfg(test)]
    pub fn act_as(&mut self, name: &str, hat: Role) {
        self.session = Some(Session {
            user_id: format!("test-{name}"),
            name: name.to_owned(),
            hat,
            hats: vec![hat],
        });
        self.set_modules_for_role();
    }

    /// Whether this role ever sees money. Doctor, Lab and Pharmacy screens
    /// show a payment word only, never an amount.
    pub fn sees_money(&self) -> bool {
        !matches!(self.role(), Role::Clinician | Role::Lab | Role::Pharmacy)
    }

    pub fn money(&self, minor: i64) -> String {
        Money::new(minor, self.currency).format()
    }

    /// Called once per frame. Drains worker events and keeps the listener in
    /// step with Settings. A newly applied page refreshes the visible screens.
    pub fn sync_tick(&mut self) {
        let port = self
            .settings
            .sync
            .enabled
            .then(|| self.settings.sync.port());
        let device_id = self.device_id();
        let name = self.settings.sync.name().to_owned();
        if self.settings.sync.enabled {
            self.discovery
                .sync(&name, self.settings.sync.port(), &device_id);
        }
        self.discovery.poll(&device_id);
        // Self-heal known peers: discovery knows each PC's stable id, so a
        // DHCP move updates the stored address instead of breaking pairing.
        if self.settings.sync.enabled {
            let mut moved = false;
            for pc in self.discovery.nearby() {
                if pc.id.is_empty() {
                    continue;
                }
                let differs = self.sync_peers.iter().any(|peer| {
                    peer.device_id.as_deref() == Some(pc.id.as_str())
                        || (peer.device_id.is_none()
                            && peer.host == pc.host
                            && peer.port == pc.port)
                }) && self.sync_peers.iter().any(|peer| {
                    (peer.device_id.as_deref() == Some(pc.id.as_str())
                        || (peer.device_id.is_none()
                            && peer.host == pc.host
                            && peer.port == pc.port))
                        && (peer.device_id.as_deref() != Some(pc.id.as_str())
                            || peer.host != pc.host
                            || peer.port != pc.port
                            || peer.name != pc.name)
                });
                if differs {
                    crate::db::update_peer_endpoint(
                        self.store.conn(),
                        &pc.id,
                        &pc.name,
                        &pc.host,
                        pc.port,
                    );
                    moved = true;
                }
            }
            if moved {
                self.sync_peers = crate::db::sync_peers(self.store.conn()).unwrap_or_default();
                self.sync_service.now();
            }
        }
        self.firewall.sync(port);
        self.firewall.poll();
        if self.firewall_allow_requested {
            self.firewall_allow_requested = false;
            self.firewall.allow();
        }

        let mut applied = 0;
        let mut reload_peers = false;
        for event in self.sync_service.drain() {
            match event {
                crate::sync::SyncEvent::Status(status) => {
                    applied = status.applied;
                    self.sync_status = status;
                    reload_peers = true;
                }
                crate::sync::SyncEvent::PairResult(result) => {
                    self.sync_pairing = false;
                    match result {
                        Ok(message) => {
                            self.notice = Some(message);
                            self.sync_peers =
                                crate::db::sync_peers(self.store.conn()).unwrap_or_default();
                            self.sync_service.now();
                        }
                        Err(message) => self.notice = Some(message),
                    }
                }
            }
        }
        if reload_peers {
            self.sync_peers = crate::db::sync_peers(self.store.conn()).unwrap_or_default();
        }
        if self.settings.sync.enabled {
            let ids: Vec<String> = self.sync_peers.iter().map(|peer| peer.id.clone()).collect();
            if self.sync_peer_ids_seen.as_ref() != Some(&ids) {
                // The receiving PC learns about a peer on the listener thread,
                // so this is the only place that can wake its worker at once.
                if self.sync_peer_ids_seen.is_some() {
                    self.sync_service.now();
                }
                self.sync_peer_ids_seen = Some(ids);
            }
        }
        if applied > self.sync_applied_seen {
            self.sync_applied_seen = applied;
            let _ = self.refresh();
        }
        self.sync_ensure_listener();
    }

    /// Start (or stop) the LAN listener when Settings change. Pairing calls
    /// this too, so the other PC's ping-back can reach us immediately.
    fn sync_ensure_listener(&mut self) {
        let sync = &self.settings.sync;
        let key = (
            sync.enabled,
            sync.sync_token.clone(),
            sync.port(),
            sync.name().to_owned(),
        );
        if self.sync_listener_key.as_ref() == Some(&key) {
            return;
        }
        self.sync_listener = None;
        self.sync_listener_key = Some(key.clone());
        if !key.0 {
            return;
        }
        let device_id = crate::db::sync::meta(self.store.conn(), "device_id").unwrap_or_default();
        let routes = crate::lan::Routes {
            token: key.1.clone(),
            device_name: key.3.clone(),
            device_id,
        };
        match crate::lan::Listener::start(key.2, routes, &self.db_path) {
            Ok(listener) => {
                self.sync_listener = Some(listener);
                self.sync_listener_key = Some(key);
            }
            Err(error) => self.notice = Some(error),
        }
    }

    pub fn sync_set_enabled(&mut self, enabled: bool) {
        self.settings.sync.enabled = enabled;
        self.settings_dirty = true;
        self.sync_service.set_enabled(enabled);
    }

    pub fn sync_now(&mut self) {
        self.sync_service.now();
    }

    /// Pair with one PC using its code — entered once. The worker runs the
    /// mutual handshake off the UI thread; `sync_pairing` carries the busy
    /// state and the result lands here as a notice via `PairResult`.
    pub fn sync_pair(&mut self, name: String, host: String, port: u16, code: String) {
        if self.sync_pairing {
            return;
        }
        if lan_http::pairing::normalize(&code).is_none() {
            self.notice =
                Some("That pairing code is not valid. Check it on the other PC".to_owned());
            return;
        }
        if !self.settings.sync.enabled {
            // Pairing back needs our own listener answering, so pairing is
            // also how sync gets turned on for this PC. Start it now, not on
            // the next frame: the other PC calls straight back to verify us.
            self.sync_set_enabled(true);
        }
        self.sync_ensure_listener();
        self.sync_pairing = true;
        self.sync_service.pair(crate::sync::service::PairJob {
            host: host.trim().to_owned(),
            port,
            code,
            name_hint: name,
            my_device_id: self.device_id(),
            my_name: self.settings.sync.name().to_owned(),
            my_host: crate::discovery::local_ip()
                .map(|ip| ip.to_string())
                .unwrap_or_default(),
            my_port: self.settings.sync.port(),
            my_token: self.settings.sync.sync_token.clone(),
        });
    }

    /// The manual fallback form: parse its port, then pair exactly like a
    /// discovered PC. Kept separate so the form stays dumb.
    pub fn sync_add_peer(&mut self) {
        let port = match self.sync_peer_draft.port.trim().parse::<u16>() {
            Ok(port) if port > 0 => port,
            _ => {
                self.notice = Some("Port must be a number between 1 and 65535.".to_owned());
                return;
            }
        };
        let draft = self.sync_peer_draft.clone();
        if draft.host.trim().is_empty() {
            self.notice = Some("Enter the other PC's address.".to_owned());
            return;
        }
        self.sync_pair(draft.name, draft.host, port, draft.token);
    }

    pub fn sync_remove_peer(&mut self, id: &str) {
        if let Err(error) = crate::db::sync::remove_sync_peer(self.store.conn(), id) {
            self.notice = Some(error.to_string());
            return;
        }
        let _ = self.refresh();
    }

    pub fn device_id(&self) -> String {
        crate::db::sync::meta(self.store.conn(), "device_id").unwrap_or_default()
    }

    pub fn refresh(&mut self) -> Result<()> {
        let conn = self.store.conn();
        self.sync_peers = crate::db::sync::sync_peers(conn).unwrap_or_default();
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
        // Lab requests for the pinned encounter, and the newest abnormal result
        // for the patient. Both feed the Lab card and the word-first callout.
        let encounter = match self.pinned_visit.clone() {
            Some(visit_id) => db::fhir::encounter_by_visit(conn, &visit_id)?,
            None => None,
        };
        self.lab_requests = match &encounter {
            Some(encounter) => db::fhir::service_requests(conn, &encounter.id)?,
            None => Vec::new(),
        };
        let patient_id = self
            .pinned_patient
            .as_ref()
            .map(|patient| patient.id.clone());
        self.abnormal_result = match patient_id {
            Some(patient_id) => db::fhir::abnormal_results(conn, &patient_id, 1)?
                .into_iter()
                .next(),
            None => None,
        };
        let conn = self.store.conn();
        let mut open = Vec::new();
        for (visit_id, patient_name) in db::open_visit_ids(conn)? {
            for line in db::lines(conn, &visit_id)? {
                if line.delivered_at.is_none() {
                    open.push((visit_id.clone(), patient_name.clone(), line));
                }
            }
        }
        self.open_lines = open;
        Ok(())
    }

    pub fn next_patient(&mut self) {
        self.close_forms();
        self.selected_encounter = None;
        self.clear_triage_draft();
        self.pinned_visit = None;
        self.pinned_patient = None;
        self.lines.clear();
        self.lab_requests.clear();
        self.give_drafts.clear();
        self.abnormal_result = None;
        self.selected.clear();
        self.handover_block = false;
        self.draft_id = None;
        self.committed_orders.clear();
        self.lab_result_line = None;
        self.lab_result_value.clear();
        self.lab_result_unit.clear();
        self.lab_result_flag.clear();
        self.clear_consult_form();
        self.tender.clear();
        self.notice = Some("Next patient".to_owned());
    }

    pub fn pin(&mut self, visit_id: &str) -> Result<()> {
        // Reopening the same visit is not a new patient context. Clearing the
        // drafts here used to throw away a note the doctor was still typing
        // whenever they glanced at the Lobby and came back.
        if self.pinned_visit.as_deref() == Some(visit_id) {
            return self.refresh();
        }
        self.pinned_visit = Some(visit_id.to_owned());
        self.selected.clear();
        self.handover_block = false;
        // A pin starts a fresh patient context. A held note is reloaded from
        // its draft when the chart opens; it is never carried across patients.
        self.draft_id = None;
        self.committed_orders.clear();
        self.lab_result_line = None;
        self.lab_result_value.clear();
        self.lab_result_unit.clear();
        self.lab_result_flag.clear();
        self.give_drafts.clear();
        self.clear_consult_form();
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
        let vitals = self.settings.vitals();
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
                if value > vitals.temperature_high_c {
                    "H"
                } else {
                    ""
                },
                &self.author_name(),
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
                if value > vitals.systolic_high {
                    "H"
                } else {
                    ""
                },
                &self.author_name(),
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
                if value > vitals.diastolic_high {
                    "H"
                } else {
                    ""
                },
                &self.author_name(),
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
                &self.author_name(),
            )?;
        }
        db::add_vitals(
            conn,
            &encounter.visit_id,
            &format!("{sys}/{dia}"),
            &pulse,
            &temp,
            &self.author_name(),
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
        // A held note comes back when the doctor reopens the chart after the
        // lab has filed its result. Loading is idempotent per open chart.
        if self.load_consult_draft()? {
            self.notice = Some("Draft restored · result filed".to_owned());
        }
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
            Role::Lab => ModuleId::lab_modules(),
            Role::Pharmacy => ModuleId::pharmacy_modules(),
            Role::Owner => ModuleId::all_modules(),
        };
        // A hat always opens on its own station. Lobby is reachable by every
        // role, so the old "only move if the station is unreachable" rule kept
        // a nurse who switched to Dr A on the queue board with no note form.
        let landing = match self.role() {
            Role::Clinician => Station::Doctor,
            Role::Lab => Station::Lab,
            Role::Pharmacy => Station::Pharmacy,
            _ => Station::Lobby,
        };
        let stations = self.stations();
        self.station = if stations.contains(&landing) {
            landing
        } else {
            stations.first().copied().unwrap_or(Station::Lobby)
        };
        self.active = self
            .modules
            .iter()
            .position(|m| *m == self.station.module())
            .unwrap_or(0);
        // Putting on the Doctor hat is the same handoff as opening the Doctor
        // rail item: a held note must be on screen when the doctor sits down.
        if self.station == Station::Doctor {
            if let Err(error) = self.load_consult_draft() {
                self.notice = Some(format!("Could not restore draft: {error}"));
            }
        }
    }

    pub fn open_station(&mut self, station: Station) {
        if self.stations().contains(&station) {
            self.station = station;
            self.open(station.module());
            // Entering the doctor station rehydrates a held note. The loader is
            // a no-op once a draft is loaded, so an in-progress form is kept.
            if station == Station::Doctor {
                if let Err(error) = self.load_consult_draft() {
                    self.notice = Some(format!("Could not restore draft: {error}"));
                }
            }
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
        let visit = db::create_visit(self.store.conn(), patient_id, reason, &self.author_name())?;
        db::fhir::ensure_encounter(self.store.conn(), &visit.id)?;
        if reason == "doctor" {
            if let Some(service) = self.services.iter().find(|s| s.id == "svc-consult") {
                let prescriber = if self.role() == Role::Clinician {
                    self.author_name()
                } else {
                    String::new()
                };
                db::add_line_full(
                    self.store.conn(),
                    &visit.id,
                    service,
                    &prescriber,
                    "",
                    "",
                    "",
                    0,
                )?;
            }
        }
        self.new_name.clear();
        self.new_phone.clear();
        self.new_age.clear();
        self.new_sex.clear();
        self.clear_allergy_draft();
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
        // Write the board and the legacy ledger together. A legacy-only write
        // left the patient in Waiting on the live board, so staff sent them
        // twice and the doctor's queue never filled.
        db::fhir::set_status(self.store.conn(), visit_id, "doctor")?;
        self.pin(visit_id)?;
        self.notice = Some("Sent to doctor".to_owned());
        // Only a hat that can actually chart follows the patient into Doctor.
        // Front stays on a reachable station with the visit pinned, so the
        // handoff never strands the rail on a station that does not exist.
        if self.stations().contains(&Station::Doctor) {
            self.open_station(Station::Doctor);
        }
        Ok(())
    }

    pub fn active_encounter(&self) -> Option<Encounter> {
        let visit_id = self.pinned_visit.as_ref()?;
        db::fhir::encounter_by_visit(self.store.conn(), visit_id)
            .ok()
            .flatten()
    }

    pub fn apply_diagnosis_bundle(&mut self, bundle: &crate::db::terminology::OrderBundle) {
        let Some(visit_id) = self.pinned_visit.clone() else {
            self.notice = Some("Select a patient visit first.".to_owned());
            return;
        };
        let Some(dx) = self.dx_selected.clone() else {
            return;
        };
        let conn = self.store.conn();
        let Ok(dx_id) = crate::db::record_visit_diagnosis(
            conn,
            &visit_id,
            &dx.code,
            &dx.title,
            &dx.title,
            &self.author_name(),
        ) else {
            self.notice = Some("Could not save diagnosis.".to_owned());
            return;
        };

        let mut added = 0usize;
        for item in &bundle.items {
            if let Some(svc) = self
                .services
                .iter()
                .find(|s| s.id == item.catalog_ref || s.name == item.catalog_ref)
            {
                if let Ok(line_id) = crate::db::add_line_full(
                    conn,
                    &visit_id,
                    svc,
                    &self.author_name(),
                    "consult",
                    "",
                    "",
                    item.default_qty,
                ) {
                    let _ = crate::db::link_line_diagnosis(conn, &line_id, &dx_id, &dx.code);
                    added += 1;
                }
            }
        }
        if let Ok(lines) = crate::db::lines(conn, &visit_id) {
            self.lines = lines;
        }
        self.notice = Some(format!("Added {} ({} items)", bundle.label, added));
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
        if service.kind == "drug" {
            let allergies = self
                .pinned_patient
                .as_ref()
                .map(|patient| patient.allergies.as_str())
                .unwrap_or("");
            if !allergies.trim().is_empty() {
                // Advisory only: name the specific allergen when the formulary
                // crosswalk knows it, otherwise fall back to the raw record.
                let conflict = self
                    .terminology
                    .allergy_conflict(&service.id, allergies)
                    .or_else(|| self.terminology.allergy_conflict(&service.name, allergies));
                self.notice = Some(match conflict {
                    Some(allergen) => format!(
                        "Allergy: {allergen} · {} · order anyway with prescriber",
                        service.name
                    ),
                    None => format!("Check allergy: {allergies} · order anyway with prescriber"),
                });
            }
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

    /// Refresh the allergy type-ahead suggestions from the draft query.
    pub fn refresh_allergy_hits(&mut self) {
        let query = self.allergy_query.clone();
        self.allergy_hits = self
            .terminology
            .search_allergens(&query, 8)
            .unwrap_or_default();
    }

    pub fn toggle_allergen(&mut self, hit: &crate::db::terminology::AllergenHit) {
        if let Some(index) = self
            .selected_allergens
            .iter()
            .position(|entry| entry.code == hit.code)
        {
            self.selected_allergens.remove(index);
        } else {
            self.selected_allergens.push(hit.clone());
        }
        self.allergy_query.clear();
        self.sync_allergy_text();
    }

    pub fn remove_allergen(&mut self, code: &str) {
        self.selected_allergens.retain(|entry| entry.code != code);
        self.sync_allergy_text();
    }

    pub fn set_allergy_other(&mut self, value: String) {
        self.allergy_other = value;
        self.sync_allergy_text();
    }

    fn sync_allergy_text(&mut self) {
        let mut parts: Vec<String> = self
            .selected_allergens
            .iter()
            .map(|entry| entry.name.clone())
            .collect();
        let other = self.allergy_other.trim();
        if !other.is_empty() {
            parts.push(other.to_owned());
        }
        self.new_allergies = parts.join(", ");
    }

    /// The advisory warning shown when a drug is about to be given.
    pub fn allergy_conflict(&self, drug_label: &str) -> Option<String> {
        let allergies = self
            .pinned_patient
            .as_ref()
            .map(|patient| patient.allergies.as_str())
            .unwrap_or("");
        self.terminology.allergy_conflict(drug_label, allergies)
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

    fn clear_new_patient_form(&mut self) {
        self.wizard_step = 0;
        self.new_name.clear();
        self.new_phone.clear();
        self.new_age.clear();
        self.new_sex.clear();
        self.clear_allergy_draft();
    }

    fn clear_allergy_draft(&mut self) {
        self.new_allergies.clear();
        self.allergy_query.clear();
        self.allergy_hits.clear();
        self.selected_allergens.clear();
        self.allergy_other.clear();
    }

    /// Escape and Next patient close an open form and drop its draft. A
    /// half-entered patient must never reappear on the next visit.
    pub fn close_forms(&mut self) {
        self.show_new = false;
        self.clear_new_patient_form();
        self.close_service_form();
    }

    pub fn close_service_form(&mut self) {
        self.show_svc_form = false;
        self.svc_edit_id = None;
        self.svc_suggest = None;
    }

    pub fn toggle_new_patient(&mut self) {
        if self.show_new {
            self.close_forms();
        } else {
            self.clear_new_patient_form();
            self.refresh_allergy_hits();
            self.show_new = true;
        }
    }

    /// Sign the note and route the patient. Every appended row gets its FHIR
    /// projection in the same call, so an export never has to guess which
    /// legacy row meant a diagnosis or a prescription.
    pub fn sign_consult(&mut self) -> Result<()> {
        let Some(encounter) = self.active_encounter() else {
            self.notice = Some("No patient selected".to_owned());
            return Ok(());
        };
        // A held consult exists only while its labs are out. Signing before the
        // result arrives would write a note the doctor has not seen yet.
        if self.draft_id.is_some() {
            let pending = db::fhir::pending_lab_results(self.store.conn(), &encounter.id)?;
            if pending > 0 {
                self.notice =
                    Some("Result still pending · file it in Lab before signing".to_owned());
                return Ok(());
            }
        }
        let author = self.author_name();
        let (author_id, _, author_hat) = self.author_snapshot();
        let conn = self.store.conn();

        if !self.complaint.trim().is_empty() {
            db::add_note(
                conn,
                &encounter.visit_id,
                &author,
                &author_id,
                &author_hat,
                "complaint",
                &self.complaint,
                true,
            )?;
        }
        if !self.plan.trim().is_empty() {
            db::add_note(
                conn,
                &encounter.visit_id,
                &author,
                &author_id,
                &author_hat,
                "plan",
                &self.plan,
                true,
            )?;
        }
        if !self.symptom_chips.is_empty() {
            db::add_note(
                conn,
                &encounter.visit_id,
                &author,
                &author_id,
                &author_hat,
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
                    if value > self.settings.vitals().temperature_high_c {
                        "H"
                    } else {
                        ""
                    },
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
        let mut committed = self.committed_orders.clone();
        for order in &drafts {
            // Lab rows created by "Order lab & hold" already exist. Skip
            // exactly as many as were committed, so a test re-added after the
            // result still becomes a new line.
            if let Some(position) = committed.iter().position(|id| id == &order.service_id) {
                committed.remove(position);
                continue;
            }
            let Some(service) = self
                .services
                .iter()
                .find(|s| s.id == order.service_id)
                .cloned()
            else {
                continue;
            };
            let instructions = if service.kind == "drug" {
                let mut text = String::new();
                if !order.dose.trim().is_empty() {
                    text.push_str(order.dose.trim());
                }
                if !order.frequency.trim().is_empty() {
                    if !text.is_empty() {
                        text.push(' ');
                    }
                    text.push_str(order.frequency.trim());
                }
                if order.days > 0 {
                    if !text.is_empty() {
                        text.push(' ');
                    }
                    text.push_str(&format!("· {} days", order.days));
                }
                text
            } else {
                String::new()
            };
            let quantity = if service.kind == "drug" {
                order.quantity
            } else {
                0
            };
            let line_id = db::add_line_full(
                conn,
                &encounter.visit_id,
                &service,
                if self.role() == Role::Clinician {
                    &author
                } else {
                    ""
                },
                "this_visit",
                &order.dose,
                &instructions,
                quantity,
            )?;
            if service.kind == "lab" || service.kind == "service" {
                let order_id = db::add_order(conn, &encounter.visit_id, &service.name, &author)?;
                db::fhir::add_service_request(
                    conn,
                    &encounter.id,
                    &encounter.patient_id,
                    service.id.as_str(),
                    &service.name,
                    service.price_minor,
                    Some(&line_id),
                    Some(&order_id),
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
                    &instructions,
                    service.price_minor,
                    &author,
                    Some(&line_id),
                )?;
            }
        }
        if let Some(draft_id) = self.draft_id.take() {
            db::consume_consult_draft(conn, &draft_id)?;
        }
        // The consultation is the doctor's own work: signing delivers it here
        // instead of leaving a cashier's "Done" as the only way to close it.
        // Tests and drugs stay open, so they still keep the visit on the board.
        let consult_ids: Vec<String> = db::lines(conn, &encounter.visit_id)?
            .into_iter()
            .filter(|line| line.kind == "consultation" && line.delivered_at.is_none())
            .map(|line| line.id)
            .collect();
        for id in consult_ids {
            db::mark_delivered(conn, &id, &author)?;
        }
        self.committed_orders.clear();
        // Signing no longer forces the encounter anywhere: the Lab and
        // Pharmacy queues are derived from the unfinished lines themselves,
        // so a signed note with a drug and a test appears in both at once.
        self.clear_consult_form();
        self.refresh()?;
        self.notice = Some("Signed · tests and medicine are in their queues".to_owned());
        self.maybe_complete_visit()?;
        Ok(())
    }

    fn clear_consult_form(&mut self) {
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
    }

    /// The lab request behind a visit line. New rows carry the line id; rows
    /// created before migration 4 fall back to the test name so an old visit
    /// can still file a result.
    pub fn line_request(&self, line: &Line) -> Option<&ServiceRequest> {
        self.lab_requests
            .iter()
            .find(|request| request.line_id.as_deref() == Some(line.id.as_str()))
            .or_else(|| {
                self.lab_requests.iter().find(|request| {
                    request.line_id.is_none()
                        && request.test_name == line.name
                        && request.status != "completed"
                })
            })
    }

    /// Open the inline result form for one lab line. The Lab row and the
    /// patient rail both call this, so the form opens the same way from either.
    pub fn focus_lab_result(&mut self, line: &Line) {
        self.lab_result_line = Some(line.id.clone());
        self.lab_result_value.clear();
        self.lab_result_unit = unit_hint(&line.name);
        self.lab_result_flag.clear();
    }

    /// Mark the sample as taken and open the inline result form on that row.
    pub fn start_sample(&mut self, line: &Line) -> Result<()> {
        let request_id = self
            .line_request(line)
            .filter(|request| request.status == "ordered")
            .map(|request| request.id.clone());
        if let Some(request_id) = request_id {
            db::fhir::start_sample(self.store.conn(), &request_id)?;
        }
        self.focus_lab_result(line);
        self.refresh()?;
        self.notice = Some(format!("Sample taken · enter the {} result", line.name));
        Ok(())
    }

    /// File a result against the row the lab is looking at, then hand the
    /// patient back to the doctor when nothing else is pending.
    pub fn save_lab_result(&mut self, line: &Line) -> Result<()> {
        let value = self.lab_result_value.trim().to_owned();
        if value.is_empty() {
            self.notice = Some("Enter the result before saving".to_owned());
            return Ok(());
        }
        let Some(request) = self.line_request(line).cloned() else {
            self.notice = Some("This test has no lab request · re-order it".to_owned());
            return Ok(());
        };
        let unit = self.lab_result_unit.trim().to_owned();
        let flag = self.lab_result_flag.clone();
        db::fhir::record_lab_result(
            self.store.conn(),
            &request.id,
            &value,
            &unit,
            &flag,
            &self.author_name(),
        )?;
        db::mark_delivered(self.store.conn(), &line.id, &self.author_name())?;
        // Filing a result no longer forces the encounter back to the doctor:
        // the doctor's queue derives from unfinished notes and pending
        // results, so the result simply appears there when it is ready.
        let _ = self.active_encounter();
        self.lab_result_line = None;
        self.lab_result_value.clear();
        self.lab_result_unit.clear();
        self.lab_result_flag.clear();
        self.refresh()?;
        self.notice = Some(if flag.is_empty() {
            format!("Result saved · {}", line.name)
        } else {
            format!("Result saved · {} · {flag}", line.name)
        });
        // Filing the result can be the last delivery on the visit. Without
        // this check the encounter stays "doctor" with no work left to do.
        self.maybe_complete_visit()?;
        Ok(())
    }

    /// Commit only the lab work, park the note in a draft and send the patient
    /// to the lab. The drug orders stay uncommitted until the note is signed.
    pub fn hold_for_result(&mut self) -> Result<()> {
        let Some(encounter) = self.active_encounter() else {
            self.notice = Some("No patient selected".to_owned());
            return Ok(());
        };
        // A restored note still lists the lab that was already committed, so
        // a second hold must not add the same line again.
        let labs: Vec<OrderDraft> = self
            .order_drafts
            .iter()
            .filter(|order| {
                order.kind == "lab" && !self.committed_orders.contains(&order.service_id)
            })
            .cloned()
            .collect();
        if labs.is_empty() {
            self.notice = Some(
                if self.order_drafts.iter().any(|order| order.kind == "lab") {
                    "Lab already ordered · waiting for the result".to_owned()
                } else {
                    "Add a lab test before holding".to_owned()
                },
            );
            return Ok(());
        }
        let mut all_committed = self.committed_orders.clone();
        for order in &labs {
            if !all_committed.contains(&order.service_id) {
                all_committed.push(order.service_id.clone());
            }
        }
        let payload = encode_consult(&ConsultPayload {
            complaint: self.complaint.clone(),
            plan: self.plan.clone(),
            bp: self.bp.clone(),
            pulse: self.pulse.clone(),
            temperature: self.temperature.clone(),
            symptoms: self.symptom_chips.clone(),
            diagnoses: self.diagnoses.clone(),
            orders: self.order_drafts.clone(),
            committed: all_committed.clone(),
        });
        let author = self.author_name();
        let conn = self.store.conn();
        for order in &labs {
            let Some(service) = self
                .services
                .iter()
                .find(|service| service.id == order.service_id)
                .cloned()
            else {
                continue;
            };
            let line_id = db::add_line_full(
                conn,
                &encounter.visit_id,
                &service,
                &author,
                "this_visit",
                "",
                "",
                0,
            )?;
            let order_id = db::add_order(conn, &encounter.visit_id, &service.name, &author)?;
            db::fhir::add_service_request(
                conn,
                &encounter.id,
                &encounter.patient_id,
                service.id.as_str(),
                &service.name,
                service.price_minor,
                Some(&line_id),
                Some(&order_id),
                &author,
            )?;
        }
        let draft_id = db::save_consult_draft(conn, &encounter.id, &payload, &author)?;
        db::fhir::set_status(conn, &encounter.visit_id, "lab")?;
        self.draft_id = Some(draft_id);
        self.committed_orders = all_committed;
        self.clear_consult_form();
        self.pinned_visit = None;
        self.pinned_patient = None;
        self.lines.clear();
        self.lab_requests.clear();
        self.refresh()?;
        self.open_station(Station::Lobby);
        self.notice = Some("Held for result · reopen the chart when the lab calls".to_owned());
        Ok(())
    }

    /// Restore a held consultation onto the chart. Returns true only when the
    /// form was actually filled from a draft.
    pub fn load_consult_draft(&mut self) -> Result<bool> {
        if self.draft_id.is_some() {
            return Ok(false);
        }
        let Some(encounter) = self.active_encounter() else {
            return Ok(false);
        };
        let Some(draft) = db::latest_consult_draft(self.store.conn(), &encounter.id)? else {
            return Ok(false);
        };
        if draft.encounter_id != encounter.id {
            return Ok(false);
        }
        let payload = decode_consult(&draft.payload_json);
        self.complaint = payload.complaint;
        self.plan = payload.plan;
        self.bp = payload.bp;
        self.pulse = payload.pulse;
        self.temperature = payload.temperature;
        self.symptom_chips = payload.symptoms;
        self.diagnoses = payload.diagnoses;
        self.order_drafts = payload.orders;
        self.committed_orders = payload.committed;
        self.draft_id = Some(draft.id);
        Ok(true)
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

    /// Open lab work across the board: undelivered lab lines. Derived from
    /// the lines themselves, not from a single encounter status, so a patient
    /// can be in the Lab and Pharmacy queues at the same time.
    pub fn lab_queue(&self) -> Vec<(String, String, Line)> {
        self.open_lines
            .iter()
            .filter(|(_, _, line)| line.kind == "lab")
            .cloned()
            .collect()
    }

    /// Open pharmacy work across the board: undelivered drug lines.
    pub fn pharmacy_queue(&self) -> Vec<(String, String, Line)> {
        self.open_lines
            .iter()
            .filter(|(_, _, line)| line.kind == "drug")
            .cloned()
            .collect()
    }

    /// Open work with money still to take: lines at Counter things were
    /// ordered for, still unpaid. The Counter is the only money screen.
    pub fn counter_queue(&self) -> Vec<(String, String, Line)> {
        self.open_lines
            .iter()
            .filter(|(_, _, line)| line.needs_payment())
            .cloned()
            .collect()
    }

    /// Whether a drug line's service has expired stock. Expired stock blocks
    /// giving; untracked stock (`None`) never blocks.
    pub fn line_expired(&self, line: &Line) -> bool {
        let today = db::today_iso();
        line.service_id
            .as_deref()
            .and_then(|id| self.services.iter().find(|s| s.id == id))
            .is_some_and(|service| service.is_expired(&today))
    }

    /// The catalog service behind a line, for its stock word on Pharmacy.
    pub fn line_service(&self, line: &Line) -> Option<&Service> {
        line.service_id
            .as_deref()
            .and_then(|id| self.services.iter().find(|s| s.id == id))
    }

    /// Give medicine for one drug line. The quantity comes from the row's
    /// give draft, or defaults to everything still left. Part giving stays
    /// open as "Part given · N left"; giving never creates a prescription.
    pub fn give_medicine(&mut self, line: &Line) -> Result<()> {
        if line.collect_before && line.needs_payment() {
            self.notice = Some("Pay at counter first".to_owned());
            return Ok(());
        }
        if self.line_expired(line) {
            self.notice = Some("Expired stock · do not give".to_owned());
            return Ok(());
        }
        let left = line.quantity_left();
        let draft = self.give_drafts.get(&line.id).cloned().unwrap_or_default();
        let quantity = if draft.trim().is_empty() {
            if left > 0 { left } else { 1 }
        } else {
            match draft.trim().parse::<i64>() {
                Ok(n) if n > 0 => n,
                _ => {
                    self.notice = Some("Type how many to give".to_owned());
                    return Ok(());
                }
            }
        };
        let quantity = if left > 0 {
            quantity.min(left)
        } else {
            quantity
        };
        let (by_id, by_name, by_hat) = self.author_snapshot();
        let still_left = db::record_drug_given(
            self.store.conn(),
            &line.id,
            quantity,
            &by_name,
            &by_id,
            &by_hat,
        )?;
        self.give_drafts.remove(&line.id);
        self.refresh()?;
        if still_left > 0 {
            self.notice = Some(format!("Part given · {still_left} left"));
        } else if line.quantity_prescribed > 0 {
            db::mark_delivered(self.store.conn(), &line.id, &self.author_name())?;
            self.refresh()?;
            self.notice = Some(format!("Given · {}", line.name));
            self.maybe_complete_visit()?;
        } else {
            // A legacy drug line has no quantity snapshot, so one give closes
            // it. It must close the visit like any other delivered line.
            db::mark_delivered(self.store.conn(), &line.id, &self.author_name())?;
            self.refresh()?;
            self.notice = Some(format!("Given · {}", line.name));
            self.maybe_complete_visit()?;
        }
        Ok(())
    }

    /// Complete the encounter only when every line is delivered, exactly as
    /// `deliver` has always behaved. Used after a final give completes a line.
    fn maybe_complete_visit(&mut self) -> Result<()> {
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
        let (received_by_id, received_by, received_by_hat) = self.author_snapshot();
        db::add_payment(
            self.store.conn(),
            &visit_id,
            &selected,
            &method,
            &received_by,
            &received_by_id,
            &received_by_hat,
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
        let (by_id, by_name, by_hat) = self.author_snapshot();
        db::mark_on_account(
            self.store.conn(),
            &visit_id,
            &ids,
            &by_name,
            &by_id,
            &by_hat,
        )?;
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
        if self.role() == Role::Owner {
            let approver = self.author_snapshot();
            return self.do_waive(&approver);
        }
        if self.permits_waive() {
            let approver = self
                .elevated_by
                .clone()
                .unwrap_or_else(|| self.author_snapshot());
            return self.do_waive(&approver);
        }
        self.ask_override();
        Ok(())
    }

    pub fn serve_next(&mut self) -> Result<()> {
        // Lab, Pharmacy and Counter serve from their derived queues (open
        // lines for that work); every other station still falls back to the
        // encounter status, then to the longest-waiting open encounter, so
        // the queue never stalls.
        let station = self.station.as_str();
        let derived = match self.station {
            Station::Lab => self
                .lab_queue()
                .first()
                .map(|(visit_id, _, _)| visit_id.clone()),
            Station::Pharmacy => self
                .pharmacy_queue()
                .first()
                .map(|(visit_id, _, _)| visit_id.clone()),
            Station::Counter => self
                .counter_queue()
                .first()
                .map(|(visit_id, _, _)| visit_id.clone()),
            _ => None,
        };
        // A derived station serves derived work only. Falling through to any
        // open patient used to pin somebody with no test to take, no drug to
        // give and nothing to pay, which looked like a broken screen.
        let target = if matches!(
            self.station,
            Station::Lab | Station::Pharmacy | Station::Counter
        ) {
            derived
        } else {
            self.board
                .iter()
                .find(|encounter| encounter.status == station)
                .or_else(|| {
                    self.board
                        .iter()
                        .find(|encounter| encounter.status != "completed")
                })
                .map(|encounter| encounter.visit_id.clone())
        };
        if let Some(id) = target {
            self.pin(&id)?;
        } else {
            self.notice = Some(format!("Nobody waiting at {}", self.station.label()));
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn deliver(&mut self, line_id: &str) -> Result<()> {
        db::mark_delivered(self.store.conn(), line_id, &self.author_name())?;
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
        // The counter closes only its own lines. Delivering a test or a drug
        // here would complete the visit before Lab or Pharmacy did the work,
        // which quietly erased their queues.
        let ids: Vec<String> = visible
            .iter()
            .filter(|line| !matches!(line.kind.as_str(), "lab" | "drug"))
            .map(|line| line.id.clone())
            .collect();
        for id in ids {
            db::mark_delivered(self.store.conn(), &id, &self.author_name())?;
        }
        self.refresh()?;
        let all_done =
            !self.lines.is_empty() && self.lines.iter().all(|line| line.delivered_at.is_some());
        if all_done {
            if let Some(id) = self.pinned_visit.clone() {
                db::fhir::set_status(self.store.conn(), &id, "completed")?;
            }
        }
        let open = self
            .lines
            .iter()
            .filter(|line| line.delivered_at.is_none())
            .count();
        let notice = if all_done {
            "Visit done · next patient".to_owned()
        } else if open == 0 {
            "Counter done".to_owned()
        } else {
            format!("Counter done · {open} item(s) still at Lab or Pharmacy")
        };
        self.pinned_visit = None;
        self.handover_block = false;
        self.refresh()?;
        self.notice = Some(notice);
        Ok(())
    }

    pub fn new_service(&mut self) {
        self.svc_edit_id = None;
        self.svc_name.clear();
        self.svc_kind = "service".to_owned();
        self.svc_price.clear();
        self.svc_no_charge = false;
        self.svc_suggest = None;
        self.svc_cost.clear();
        self.svc_collect_before = false;
        self.svc_requires_prescription = false;
        self.svc_stock.clear();
        self.svc_expiry.clear();
        self.show_svc_form = true;
        self.svc_jump_to_form = true;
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
        self.svc_no_charge = service.price_minor == 0;
        self.svc_suggest = None;
        self.svc_cost = plain_amount(service.cost_minor, self.currency);
        self.svc_collect_before = service.collect_before;
        self.svc_requires_prescription = service.requires_prescription;
        self.svc_stock = service
            .stock_on_hand
            .map(|n| n.to_string())
            .unwrap_or_default();
        self.svc_expiry = service.expiry_date.clone().unwrap_or_default();
        self.show_svc_form = true;
        self.svc_jump_to_form = true;
    }

    pub fn save_service(&mut self) -> Result<()> {
        if self.svc_name.trim().is_empty() {
            self.notice = Some("Enter a service name".to_owned());
            return Ok(());
        }
        if !self.svc_no_charge && self.svc_price.trim().is_empty() {
            self.notice = Some("Enter a price, or mark it No charge".to_owned());
            return Ok(());
        }
        let price = if self.svc_no_charge {
            0
        } else {
            Money::parse(self.svc_price.trim(), self.currency)
                .map(|m| m.minor())
                .unwrap_or(0)
        };
        let cost = Money::parse(self.svc_cost.trim(), self.currency)
            .map(|m| m.minor())
            .unwrap_or(0);
        let stock = match self.svc_stock.trim().parse::<i64>() {
            Ok(n) if n >= 0 => Some(n),
            _ => None,
        };
        let expiry = {
            let trimmed = self.svc_expiry.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_owned())
            }
        };
        let id = self.svc_edit_id.clone().unwrap_or_else(db::new_id);
        let service = db::Service {
            id,
            name: self.svc_name.clone(),
            kind: self.svc_kind.clone(),
            price_minor: price,
            cost_minor: cost,
            collect_before: self.svc_collect_before,
            requires_prescription: self.svc_requires_prescription,
            stock_on_hand: stock,
            expiry_date: expiry,
        };
        db::save_service(self.store.conn(), &service)?;
        self.show_svc_form = false;
        self.svc_suggest = None;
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
        vec![
            Self::Queue,
            Self::Lab,
            Self::Pharmacy,
            Self::Counter,
            Self::Today,
            Self::Chart,
        ]
    }
    pub fn clinician_modules() -> Vec<Self> {
        vec![
            Self::Consult,
            Self::Queue,
            Self::Lab,
            Self::Pharmacy,
            Self::Chart,
        ]
    }
    pub fn lab_modules() -> Vec<Self> {
        vec![Self::Queue, Self::Lab, Self::Chart]
    }
    pub fn pharmacy_modules() -> Vec<Self> {
        vec![Self::Queue, Self::Pharmacy, Self::Chart]
    }
    pub fn all_modules() -> Vec<Self> {
        vec![
            Self::Queue,
            Self::Consult,
            Self::Lab,
            Self::Pharmacy,
            Self::Counter,
            Self::Today,
            Self::Chart,
            Self::Services,
            Self::Settings,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::MIGRATIONS;
    use crate::settings::Settings;
    use rusqlite::params;
    use std::path::PathBuf;
    use storage::Store;

    #[test]
    fn quick_added_service_requires_a_price_unless_marked_no_charge() {
        let mut store = Store::open_in_memory().expect("store");
        store.migrate(MIGRATIONS).expect("migrate");
        let mut state =
            State::new(store, Settings::default(), PathBuf::from(":memory:")).expect("state");
        state.svc_name = "Paracetamol".to_owned();
        state.svc_kind = "drug".to_owned();
        let before = state.services.len();
        state.save_service().expect("save");
        assert_eq!(
            state.services.len(),
            before,
            "blank price without No charge must not save"
        );
        state.svc_no_charge = true;
        state.save_service().expect("save");
        let saved = state
            .services
            .iter()
            .find(|s| s.name == "Paracetamol")
            .expect("saved");
        assert_eq!(saved.price_minor, 0);
        assert_eq!(saved.kind, "drug");
    }

    #[test]
    fn triage_saves_vitals_and_routes_the_patient() {
        let mut store = Store::open_in_memory().expect("store");
        store.migrate(MIGRATIONS).expect("migrate");
        let mut state =
            State::new(store, Settings::default(), PathBuf::from(":memory:")).expect("state");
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
    fn signing_a_note_writes_fhir_projections_queues_do_the_routing() {
        let mut store = Store::open_in_memory().expect("store");
        store.migrate(MIGRATIONS).expect("migrate");
        let mut state =
            State::new(store, Settings::default(), PathBuf::from(":memory:")).expect("state");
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
        // Signing no longer forces the encounter to Pharmacy; both queues
        // derive from the unfinished lines instead.
        assert_eq!(encounter.status, "doctor", "unchanged by signing");
        assert_eq!(state.lab_queue().len(), 1, "the test waits in Lab");
        assert_eq!(
            state.pharmacy_queue().len(),
            1,
            "the drug waits in Pharmacy"
        );
        let lines = db::lines(state.store.conn(), &visit_id).expect("lines");
        let drug = lines.iter().find(|l| l.kind == "drug").expect("drug line");
        assert_eq!(drug.service_id.as_deref(), Some("svc-artemether"));
        assert!(
            !drug.dose.is_empty(),
            "dose rides the line, not a re-lookup"
        );
        assert!(drug.quantity_prescribed > 0, "quantity is snapshotted");
        let meds = db::fhir::medication_requests(state.store.conn(), &encounter.id).expect("meds");
        assert_eq!(meds[0].line_id.as_deref(), Some(drug.id.as_str()));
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
        let mut state =
            State::new(store, Settings::default(), PathBuf::from(":memory:")).expect("state");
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
        let mut state =
            State::new(store, Settings::default(), PathBuf::from(":memory:")).expect("state");
        let patient = create_test_patient(&mut state);
        state.check_in(&patient, "doctor").expect("check in");
        let visit_id = state.pinned_visit.clone().expect("pinned");
        state.add_order("svc-malaria").expect("lab order");
        state.add_order("svc-artemether").expect("drug order");
        state.sign_consult().expect("sign");

        let encounter = db::fhir::encounter_by_visit(state.store.conn(), &visit_id)
            .expect("query")
            .expect("present");
        assert_eq!(
            encounter.status, "waiting",
            "check-in alone leaves them waiting; signing moves nobody"
        );
        assert_eq!(state.lab_queue().len(), 1);
        assert_eq!(state.pharmacy_queue().len(), 1);

        // Money is taken only at Counter; Lab works from the derived queue.
        state.open_station(Station::Counter);
        let lab = state
            .lines
            .iter()
            .find(|l| l.kind == "lab")
            .cloned()
            .expect("lab line");
        state.selected = vec![lab.id.clone()];
        state.tender = "2000".to_owned();
        state.take_payment().expect("counter pays the test");
        state.open_station(Station::Lab);
        let lab = state.visible_lines();
        assert_eq!(lab.len(), 1, "lab sees only its own item");
        assert_eq!(lab[0].kind, "lab");
        assert_eq!(lab[0].status(), "Paid ✓");
        state.deliver(&lab[0].id).expect("sample taken");
        let still = db::fhir::encounter_by_visit(state.store.conn(), &visit_id)
            .expect("query")
            .expect("present");
        assert_ne!(still.status, "completed", "pharmacy item is still out");

        // Pharmacy: pay at Counter, then give the medicine.
        state.open_station(Station::Counter);
        let drug = state
            .lines
            .iter()
            .find(|l| l.kind == "drug")
            .cloned()
            .expect("drug line");
        state.selected = vec![drug.id.clone()];
        state.tender = "3500".to_owned();
        state.take_payment().expect("counter pays the drug");
        state.open_station(Station::Pharmacy);
        let drug = state.visible_lines();
        assert_eq!(drug.len(), 1, "pharmacy sees only its own item");
        assert_eq!(drug[0].kind, "drug");
        assert_eq!(drug[0].status(), "Paid ✓", "paid before it is given");
        let drug = drug[0].clone();
        state.give_medicine(&drug).expect("give medicine");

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

    /// The whole clinic in one test: check in at the desk, send to the doctor,
    /// sign a note with a test and a drug, pay at the counter, then let Lab and
    /// Pharmacy finish their own work. Every role handoff uses only the public
    /// `State` calls the screens make, so a broken flow fails here.
    #[test]
    fn full_clinic_flow_from_walk_in_to_completed_visit() {
        let mut store = Store::open_in_memory().expect("store");
        store.migrate(MIGRATIONS).expect("migrate");
        let mut state =
            State::new(store, Settings::default(), PathBuf::from(":memory:")).expect("state");

        fn find_line(state: &State, visit_id: &str, kind: &str) -> crate::db::Line {
            db::lines(state.store.conn(), visit_id)
                .expect("lines")
                .into_iter()
                .find(|line| line.kind == kind)
                .unwrap_or_else(|| panic!("no {kind} line"))
        }

        // Front desk: the three-step wizard, choosing "See a doctor".
        state.show_new = true;
        state.new_name = "Anna N.".to_owned();
        state.new_phone = "0700000001".to_owned();
        state.wizard_next().expect("step two");
        state.wizard_next().expect("step three");
        state.wizard_commit("doctor").expect("check in");
        assert_eq!(state.board.len(), 1);
        let visit_id = state.pinned_visit.clone().expect("pinned");
        assert_eq!(state.board[0].status, "waiting");

        // Sending must move the live board, not just the legacy visit. Front
        // has no Doctor station, so the hat must stay on a reachable station.
        state.send_to_doctor(&visit_id).expect("send");
        let board = state
            .board
            .iter()
            .find(|encounter| encounter.visit_id == visit_id)
            .expect("still on board");
        assert_eq!(board.status, "doctor", "send must move the live board");
        assert_eq!(state.station, Station::Lobby);
        assert!(state.stations().contains(&state.station));

        // Clinician: sign a note with one test and one medicine.
        state.act_as("Dr A", Role::Clinician);
        state.set_modules_for_role();
        assert_eq!(state.station, Station::Doctor);
        state.complaint = "Fever and cough".to_owned();
        state.add_order("svc-malaria").expect("test");
        state.add_order("svc-artemether").expect("drug");
        state.sign_consult().expect("sign");
        assert_eq!(state.lab_queue().len(), 1);
        assert_eq!(state.pharmacy_queue().len(), 1);

        // Counter: both collect-before items are paid in one taking.
        state.act_as("Mary", Role::Front);
        state.set_modules_for_role();
        state.open_station(Station::Counter);
        state.serve_next().expect("serve at counter");
        assert_eq!(state.pinned_visit.as_deref(), Some(visit_id.as_str()));
        state.select_all_to_pay();
        state.tender = "10000".to_owned();
        state.take_payment().expect("payment");
        assert!(state.lines.iter().all(|line| !line.needs_payment()));

        // Counter's Done closes the counter's own line only. Lab and Pharmacy
        // still have work to do, so it must not deliver theirs.
        state.done().expect("counter done");
        assert!(
            find_line(&state, &visit_id, "consultation")
                .delivered_at
                .is_some()
        );
        assert!(
            find_line(&state, &visit_id, "lab").delivered_at.is_none(),
            "counter must not deliver the lab's work"
        );
        assert!(
            find_line(&state, &visit_id, "drug").delivered_at.is_none(),
            "counter must not deliver pharmacy's work"
        );

        // Lab: take the sample and file the result.
        state.act_as("Lab", Role::Lab);
        state.set_modules_for_role();
        assert_eq!(state.station, Station::Lab);
        state.serve_next().expect("serve in lab");
        assert_eq!(state.pinned_visit.as_deref(), Some(visit_id.as_str()));
        let lab = find_line(&state, &visit_id, "lab");
        state.start_sample(&lab).expect("sample");
        state.lab_result_value = "Negative".to_owned();
        state.save_lab_result(&lab).expect("result");
        assert!(find_line(&state, &visit_id, "lab").delivered_at.is_some());
        assert!(find_line(&state, &visit_id, "drug").delivered_at.is_none());
        let still = db::fhir::encounter_by_visit(state.store.conn(), &visit_id)
            .expect("query")
            .expect("present");
        assert_ne!(still.status, "completed", "pharmacy item is still out");

        // Pharmacy: give the medicine, which closes the last open line.
        state.act_as("Pharmacy", Role::Pharmacy);
        state.set_modules_for_role();
        assert_eq!(state.station, Station::Pharmacy);
        state.serve_next().expect("serve in pharmacy");
        let drug = find_line(&state, &visit_id, "drug");
        state.give_medicine(&drug).expect("give");

        let finished = db::fhir::encounter_by_visit(state.store.conn(), &visit_id)
            .expect("query")
            .expect("present");
        assert_eq!(finished.status, "completed", "every line delivered");
        assert!(
            state
                .board
                .iter()
                .all(|encounter| encounter.visit_id != visit_id)
        );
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
        let closed_at: Option<i64> = state
            .store
            .conn()
            .query_row(
                "SELECT closed_at FROM visits WHERE id = ?1",
                params![visit_id],
                |row| row.get(0),
            )
            .expect("close time");
        assert!(
            closed_at.is_some(),
            "a completed visit carries a close time"
        );
    }

    #[test]
    fn closing_a_form_drops_its_draft() {
        let mut store = Store::open_in_memory().expect("store");
        store.migrate(MIGRATIONS).expect("migrate");
        let mut state =
            State::new(store, Settings::default(), PathBuf::from(":memory:")).expect("state");
        state.show_new = true;
        state.wizard_step = 2;
        state.new_name = "Half entered".to_owned();
        state.close_forms();
        assert!(!state.show_new);
        assert_eq!(state.wizard_step, 0);
        assert!(state.new_name.is_empty());
        state.toggle_new_patient();
        assert!(state.show_new);
        assert_eq!(state.wizard_step, 0, "reopening starts at the first step");
    }

    #[test]
    fn putting_on_the_doctor_hat_restores_a_held_note() {
        let (mut state, _patient, visit_id) = doctor_with_patient();
        state.complaint = "Fever for three days".to_owned();
        state.add_order("svc-malaria").expect("lab");
        state.hold_for_result().expect("hold");
        file_lab_result(&mut state, &visit_id, "Negative", "");

        state.act_as("Dr A", Role::Clinician);
        state.set_modules_for_role();
        assert_eq!(state.station, Station::Doctor);
        assert_eq!(state.complaint, "Fever for three days");
        assert!(state.draft_id.is_some(), "the held note is back on screen");
    }

    #[test]
    fn switching_hats_lands_on_the_hats_own_station() {
        let mut store = Store::open_in_memory().expect("store");
        store.migrate(MIGRATIONS).expect("migrate");
        let mut state =
            State::new(store, Settings::default(), PathBuf::from(":memory:")).expect("state");
        for (staff, hat, station) in [
            ("Dr A", Role::Clinician, Station::Doctor),
            ("Lab", Role::Lab, Station::Lab),
            ("Pharmacy", Role::Pharmacy, Station::Pharmacy),
            ("Mary", Role::Front, Station::Lobby),
            ("Owner", Role::Owner, Station::Lobby),
        ] {
            state.act_as(staff, hat);
            state.set_modules_for_role();
            assert_eq!(
                state.station, station,
                "{staff} landed on the wrong station"
            );
            assert!(state.stations().contains(&state.station));
        }
    }

    #[test]
    fn owner_setup_sign_in_and_money_hat_switch_use_the_real_pin_paths() {
        let mut store = Store::open_in_memory().expect("store");
        store.migrate(MIGRATIONS).expect("migrate");
        let mut state =
            State::new(store, Settings::default(), PathBuf::from(":memory:")).expect("state");
        assert!(state.locked());
        assert!(!state.owner_set_up());

        state.setup.name = "Amina".to_owned();
        state.setup.password = "correct horse battery".to_owned();
        state.setup.confirm = "correct horse battery".to_owned();
        state.create_owner();
        assert!(state.owner_set_up());
        assert!(state.locked(), "the recovery code hides the workspace");
        state.acknowledge_code();
        assert!(!state.locked());
        assert_eq!(state.role(), Role::Owner);

        // A multi-hat doctor: one PIN, primary Clinician, Front held too.
        let pin_hash = crate::auth::hash("482913").expect("hash");
        let doctor = crate::db::staff::insert_user(
            state.store.conn(),
            "Dr Multi",
            &[Role::Clinician, Role::Front, Role::Lab],
            Role::Clinician,
            crate::auth::CredentialKind::Pin,
            &pin_hash,
        )
        .expect("insert doctor");
        state.reload_users();

        state.lock();
        assert!(state.session.is_none());
        state.choose_user(&doctor.id);
        state.sign_in.secret = "000000".to_owned();
        state.sign_in();
        assert!(state.session.is_none(), "wrong PIN must not sign in");
        state.choose_user(&doctor.id);
        state.sign_in.secret = "482913".to_owned();
        state.sign_in();
        let session = state.session.clone().expect("signed in");
        assert_eq!(session.hat, Role::Clinician);
        assert_eq!(session.hats.len(), 3);
        assert_eq!(state.station, Station::Doctor);

        // Clinical hats are one tap; the money hat asks for the PIN again.
        state.switch_hat(Role::Lab);
        assert_eq!(state.role(), Role::Lab);
        state.switch_hat(Role::Front);
        assert_eq!(state.role(), Role::Lab, "money hat must wait for the PIN");
        assert!(state.hat_switch.is_some());
        state.hat_switch.as_mut().expect("prompt").secret = "482913".to_owned();
        state.approve_hat_switch();
        assert_eq!(state.role(), Role::Front);
        assert!(state.sees_money());
    }

    #[test]
    fn counter_done_blocks_on_unpaid_items_until_they_are_taken() {
        let (mut state, _patient, visit_id) = doctor_with_patient();
        state.add_order("svc-artemether").expect("drug");
        state.sign_consult().expect("sign");
        state.open_station(Station::Counter);

        state.done().expect("first done");
        assert!(state.handover_block, "unpaid items must stop the handover");
        let drug = db::lines(state.store.conn(), &visit_id)
            .expect("lines")
            .into_iter()
            .find(|line| line.kind == "drug")
            .expect("drug line");
        assert!(drug.delivered_at.is_none());

        state.select_all_to_pay();
        state.tender = state.amount_due().to_string();
        state.take_payment().expect("payment");
        assert!(!state.handover_block);
        state.done().expect("second done");
        let visit = db::visit_by_id(state.store.conn(), &visit_id)
            .expect("query")
            .expect("present");
        assert_ne!(visit.status, "done", "pharmacy still has work");
    }

    #[test]
    fn reopening_the_same_visit_keeps_the_note_but_a_new_patient_clears_it() {
        let (mut state, _patient, visit_id) = doctor_with_patient();
        state.complaint = "Still typing this note".to_owned();
        state.pin(&visit_id).expect("reopen the same visit");
        assert_eq!(state.complaint, "Still typing this note");

        let other = create_test_patient(&mut state);
        state.check_in(&other, "doctor").expect("new patient");
        assert!(
            state.complaint.is_empty(),
            "a new visit starts a fresh note"
        );
    }

    #[test]
    fn open_work_from_an_old_visit_stays_in_the_queue() {
        let (mut state, _patient, visit_id) = doctor_with_patient();
        state.add_order("svc-malaria").expect("lab");
        state.sign_consult().expect("sign");
        let thirty_days_ago = crate::db::now() - 30 * 86_400;
        state
            .store
            .conn()
            .execute(
                "UPDATE visits SET opened_at = ?2 WHERE id = ?1",
                params![visit_id, thirty_days_ago],
            )
            .expect("backdate visit");
        state.refresh().expect("refresh");
        assert_eq!(state.lab_queue().len(), 1, "old open work must not vanish");
    }

    #[test]
    fn serve_next_never_pins_a_patient_with_no_work_at_the_station() {
        let mut store = Store::open_in_memory().expect("store");
        store.migrate(MIGRATIONS).expect("migrate");
        let mut state =
            State::new(store, Settings::default(), PathBuf::from(":memory:")).expect("state");
        let patient = create_test_patient(&mut state);
        // A doctor visit with only a free consultation: no test, no drug,
        // nothing to pay.
        state.check_in(&patient, "doctor").expect("check in");

        for station in [Station::Lab, Station::Pharmacy, Station::Counter] {
            state.open_station(station);
            state.pinned_visit = None;
            state.serve_next().expect("serve");
            assert!(
                state.pinned_visit.is_none(),
                "{} served a patient with no work",
                station.label()
            );
            assert!(
                state
                    .notice
                    .as_deref()
                    .is_some_and(|notice| notice.contains("Nobody waiting")),
                "{} gave no reason",
                station.label()
            );
        }
    }

    /// A checked-in patient sitting in front of the doctor.
    fn doctor_with_patient() -> (State, String, String) {
        let mut store = Store::open_in_memory().expect("store");
        store.migrate(MIGRATIONS).expect("migrate");
        let mut state =
            State::new(store, Settings::default(), PathBuf::from(":memory:")).expect("state");
        let patient = create_test_patient(&mut state);
        state.check_in(&patient, "doctor").expect("check in");
        let visit_id = state.pinned_visit.clone().expect("pinned");
        state.send_to_doctor(&visit_id).expect("to doctor");
        (state, patient, visit_id)
    }

    /// Pay for and file one result the way the Lab card does: pick the first
    /// undelivered lab line, take the sample, then save the result.
    fn file_lab_result(state: &mut State, visit_id: &str, value: &str, flag: &str) -> String {
        state.pin(visit_id).expect("pin");
        state.open_station(Station::Lab);
        let lab = state
            .visible_lines()
            .into_iter()
            .find(|line| line.kind == "lab" && line.delivered_at.is_none())
            .expect("lab line");
        if lab.needs_payment() {
            // Money moves at Counter, never at the Lab bench.
            state.open_station(Station::Counter);
            state.selected = vec![lab.id.clone()];
            state.tender = "10000".to_owned();
            state.take_payment().expect("counter payment");
            state.open_station(Station::Lab);
        }
        state.start_sample(&lab).expect("sample");
        state.lab_result_value = value.to_owned();
        state.lab_result_flag = flag.to_owned();
        state.save_lab_result(&lab).expect("result");
        lab.id
    }

    #[test]
    fn a_lab_result_writes_the_legacy_row_and_an_observation() {
        let (mut state, _patient, visit_id) = doctor_with_patient();
        state.add_order("svc-malaria").expect("lab order");
        state.sign_consult().expect("sign");
        let encounter = state.active_encounter().expect("encounter");

        file_lab_result(&mut state, &visit_id, "Positive", "A");

        let labs = db::fhir::observations(state.store.conn(), &encounter.id, "laboratory")
            .expect("observations");
        assert_eq!(labs.len(), 1);
        assert_eq!(labs[0].display_name, "Malaria test");
        assert_eq!(labs[0].value_text, "Positive");
        assert_eq!(labs[0].abnormal_flag, "A");
        let legacy: i64 = state
            .store
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM results r JOIN orders o ON o.id = r.order_id
                  WHERE o.visit_id = ?1",
                params![visit_id],
                |row| row.get(0),
            )
            .expect("legacy results");
        assert_eq!(legacy, 1, "the printer still sees one result row");
        let order_status: String = state
            .store
            .conn()
            .query_row(
                "SELECT status FROM orders WHERE visit_id = ?1",
                params![visit_id],
                |row| row.get(0),
            )
            .expect("legacy order");
        assert_eq!(order_status, "completed");
        let requests =
            db::fhir::service_requests(state.store.conn(), &encounter.id).expect("requests");
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].status, "completed");
        assert_eq!(
            db::fhir::pending_lab_results(state.store.conn(), &encounter.id).expect("pending"),
            0
        );
    }

    #[test]
    fn holding_for_a_lab_commits_it_once_and_parks_the_note() {
        let (mut state, _patient, visit_id) = doctor_with_patient();
        state.complaint = "Fever for three days".to_owned();
        state.plan = "Treat malaria".to_owned();
        state.toggle_symptom("Fever");
        state.add_diagnosis("B50.9", "Plasmodium falciparum malaria");
        state.add_order("svc-malaria").expect("lab");
        state.add_order("svc-artemether").expect("drug");
        state.hold_for_result().expect("hold");

        let encounter = db::fhir::encounter_by_visit(state.store.conn(), &visit_id)
            .expect("query")
            .expect("present");
        assert_eq!(encounter.status, "lab");
        assert!(state.draft_id.is_some());
        assert!(state.order_drafts.is_empty(), "the screen is cleared");
        assert_eq!(state.committed_orders, vec!["svc-malaria".to_owned()]);
        let lines = db::lines(state.store.conn(), &visit_id).expect("lines");
        assert_eq!(
            lines.iter().filter(|line| line.kind == "lab").count(),
            1,
            "the lab is committed once"
        );
        let requests =
            db::fhir::service_requests(state.store.conn(), &encounter.id).expect("requests");
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].status, "ordered");
        assert_eq!(
            db::fhir::pending_lab_results(state.store.conn(), &encounter.id).expect("pending"),
            1
        );

        let draft = db::latest_consult_draft(state.store.conn(), &encounter.id)
            .expect("draft")
            .expect("draft saved");
        let payload = decode_consult(&draft.payload_json);
        assert_eq!(payload.complaint, "Fever for three days");
        assert_eq!(payload.orders.len(), 2, "the drug order waits in the draft");
        assert_eq!(payload.committed, vec!["svc-malaria".to_owned()]);
    }

    #[test]
    fn opening_the_doctor_station_restores_the_note_and_cannot_rehold_the_lab() {
        let (mut state, _patient, visit_id) = doctor_with_patient();
        state.act_as("Dr A", Role::Clinician);
        state.set_modules_for_role();
        state.complaint = "Fever for three days".to_owned();
        state.add_order("svc-malaria").expect("lab");
        state.hold_for_result().expect("hold");
        file_lab_result(&mut state, &visit_id, "Positive", "A");

        // The doctor comes back to their station, not through the Lobby card.
        state.open_station(Station::Doctor);
        assert_eq!(
            state.complaint, "Fever for three days",
            "the held note is on screen"
        );
        assert_eq!(state.committed_orders, vec!["svc-malaria".to_owned()]);

        // The restored row still lists the lab, but it is already committed.
        state.hold_for_result().expect("repeat hold is a no-op");
        let lines = db::lines(state.store.conn(), &visit_id).expect("lines");
        assert_eq!(
            lines.iter().filter(|line| line.kind == "lab").count(),
            1,
            "the held lab is committed once"
        );
        assert_eq!(
            state.pinned_visit.as_deref(),
            Some(visit_id.as_str()),
            "a repeat hold leaves the patient on screen"
        );
    }

    #[test]
    fn resuming_a_held_note_skips_the_lab_and_consumes_the_draft() {
        let (mut state, _patient, visit_id) = doctor_with_patient();
        state.complaint = "Fever for three days".to_owned();
        state.plan = "Treat malaria".to_owned();
        state.toggle_symptom("Fever");
        state.add_diagnosis("B50.9", "Plasmodium falciparum malaria");
        state.add_order("svc-malaria").expect("lab");
        state.add_order("svc-artemether").expect("drug");
        state.hold_for_result().expect("hold");

        file_lab_result(&mut state, &visit_id, "Positive", "A");
        let encounter = db::fhir::encounter_by_visit(state.store.conn(), &visit_id)
            .expect("query")
            .expect("present");
        assert_eq!(
            encounter.status, "lab",
            "filing a result moves nobody; the doctor derives the queue"
        );

        assert!(state.load_consult_draft().expect("reload"));
        assert_eq!(state.complaint, "Fever for three days");
        assert_eq!(state.order_drafts.len(), 2);
        assert_eq!(state.committed_orders, vec!["svc-malaria".to_owned()]);

        state.sign_consult().expect("sign");
        let lines = db::lines(state.store.conn(), &visit_id).expect("lines");
        assert_eq!(
            lines.iter().filter(|line| line.kind == "lab").count(),
            1,
            "the held lab is not repeated"
        );
        assert_eq!(lines.iter().filter(|line| line.kind == "drug").count(), 1);
        let requests =
            db::fhir::service_requests(state.store.conn(), &encounter.id).expect("requests");
        assert_eq!(requests.len(), 1, "the held request is reused");
        assert_eq!(requests[0].status, "completed");
        assert_eq!(
            db::fhir::medication_requests(state.store.conn(), &encounter.id)
                .expect("medicines")
                .len(),
            1
        );
        assert!(
            db::latest_consult_draft(state.store.conn(), &encounter.id)
                .expect("draft")
                .is_none(),
            "the draft is consumed on signing"
        );
        let after = db::fhir::encounter_by_visit(state.store.conn(), &visit_id)
            .expect("query")
            .expect("present");
        assert_eq!(after.status, "lab", "signing still moves nobody");
        assert_eq!(
            state.pharmacy_queue().len(),
            1,
            "the drug is in the Pharmacy queue"
        );
    }

    #[test]
    fn abnormal_results_are_read_newest_first_for_the_patient() {
        let (mut state, patient, visit_id) = doctor_with_patient();
        state.add_order("svc-malaria").expect("first lab");
        state.add_order("svc-cbc").expect("second lab");
        state.sign_consult().expect("sign");

        file_lab_result(&mut state, &visit_id, "Positive", "A");
        file_lab_result(&mut state, &visit_id, "4.2", "L");

        let abnormal =
            db::fhir::abnormal_results(state.store.conn(), &patient, 5).expect("abnormal");
        assert_eq!(abnormal.len(), 2);
        assert_eq!(abnormal[0].display_name, "Full CBC");
        assert_eq!(abnormal[0].abnormal_flag, "L");
        assert_eq!(abnormal[1].display_name, "Malaria test");
        assert_eq!(abnormal[1].abnormal_flag, "A");
    }

    #[test]
    fn part_giving_stays_open_and_stocks_decrement() {
        let (mut state, _patient, visit_id) = doctor_with_patient();
        // Seed a tracked drug: 10 on hand, not expired.
        state.svc_edit_id = Some("svc-artemether".to_owned());
        state.svc_name = "Artemether".to_owned();
        state.svc_kind = "drug".to_owned();
        state.svc_price = "35".to_owned();
        state.svc_stock = "10".to_owned();
        state.svc_expiry.clear();
        state.save_service().expect("track stock");
        state.add_order("svc-artemether").expect("drug order");
        state.order_drafts[0].quantity = 5;
        state.sign_consult().expect("sign");

        state.open_station(Station::Pharmacy);
        let mut drug = state.visible_lines()[0].clone();
        assert_eq!(drug.quantity_prescribed, 5);
        state.give_drafts.insert(drug.id.clone(), "2".to_owned());
        state.give_medicine(&drug).expect("part give");
        assert!(
            state.notice.as_deref() == Some("Part given · 3 left"),
            "notice was {:?}",
            state.notice
        );
        drug = db::lines(state.store.conn(), &visit_id)
            .expect("lines")
            .into_iter()
            .find(|l| l.kind == "drug")
            .expect("drug line");
        assert_eq!(drug.quantity_given, 2);
        assert_eq!(drug.quantity_left(), 3);
        assert!(drug.delivered_at.is_none(), "part-given stays open");
        let service = db::service_by_id(state.store.conn(), "svc-artemether")
            .expect("query")
            .expect("service");
        assert_eq!(
            service.stock_on_hand,
            Some(8),
            "stock drops silently by what was given"
        );
        assert_eq!(state.pharmacy_queue().len(), 1, "still waiting in Pharmacy");
    }

    #[test]
    fn expired_stock_blocks_giving() {
        let (mut state, _patient, _visit_id) = doctor_with_patient();
        state.svc_edit_id = Some("svc-artemether".to_owned());
        state.svc_name = "Artemether".to_owned();
        state.svc_kind = "drug".to_owned();
        state.svc_price = "35".to_owned();
        state.svc_stock = "10".to_owned();
        state.svc_expiry = "2000-01-01".to_owned();
        state.save_service().expect("track expired stock");
        state.add_order("svc-artemether").expect("drug order");
        state.sign_consult().expect("sign");

        state.open_station(Station::Pharmacy);
        let drug = state.visible_lines()[0].clone();
        assert!(state.line_expired(&drug));
        state
            .give_medicine(&drug)
            .expect("give is a word, not an error");
        assert_eq!(state.notice.as_deref(), Some("Expired stock · do not give"));
        let line = state
            .lines
            .iter()
            .find(|l| l.kind == "drug")
            .expect("drug line");
        assert_eq!(line.quantity_given, 0, "nothing was given");
    }

    #[test]
    fn signing_a_consult_only_visit_completes_it() {
        let (mut state, _patient, visit_id) = doctor_with_patient();
        state.complaint = "Fever".to_owned();
        state.sign_consult().expect("sign");

        let lines = db::lines(state.store.conn(), &visit_id).expect("lines");
        assert_eq!(lines.len(), 1, "only the free consultation was ordered");
        assert!(
            lines[0].delivered_at.is_some(),
            "signing delivers the doctor's own line"
        );
        let encounter = db::fhir::encounter_by_visit(state.store.conn(), &visit_id)
            .expect("query")
            .expect("present");
        assert_eq!(encounter.status, "completed");
        assert!(state.board.iter().all(|e| e.visit_id != visit_id));
    }

    #[test]
    fn signing_delivers_the_consult_without_a_counter_done() {
        let (mut state, _patient, visit_id) = doctor_with_patient();
        state.add_order("svc-malaria").expect("lab");
        state.add_order("svc-artemether").expect("drug");
        state.sign_consult().expect("sign");

        let lines = db::lines(state.store.conn(), &visit_id).expect("lines");
        let consult = lines
            .iter()
            .find(|line| line.kind == "consultation")
            .expect("consult line");
        assert!(
            consult.delivered_at.is_some(),
            "the consult no longer waits for a cashier's Done"
        );
        let encounter = db::fhir::encounter_by_visit(state.store.conn(), &visit_id)
            .expect("query")
            .expect("present");
        assert_eq!(
            encounter.status, "doctor",
            "the test and the drug still keep the visit open"
        );
        assert_eq!(state.lab_queue().len(), 1);
        assert_eq!(state.pharmacy_queue().len(), 1);
    }

    #[test]
    fn a_final_lab_result_closes_the_visit() {
        let (mut state, _patient, visit_id) = doctor_with_patient();
        state.add_order("svc-malaria").expect("lab");
        state.sign_consult().expect("sign");

        file_lab_result(&mut state, &visit_id, "Negative", "");

        let lines = db::lines(state.store.conn(), &visit_id).expect("lines");
        assert!(
            lines.iter().all(|line| line.delivered_at.is_some()),
            "every line is delivered"
        );
        let encounter = db::fhir::encounter_by_visit(state.store.conn(), &visit_id)
            .expect("query")
            .expect("present");
        assert_eq!(
            encounter.status, "completed",
            "filing the last line must close the encounter"
        );
    }

    #[test]
    fn a_legacy_drug_line_without_quantity_still_closes_the_visit() {
        let (mut state, _patient, visit_id) = doctor_with_patient();
        let service = db::service_by_id(state.store.conn(), "svc-artemether")
            .expect("service")
            .expect("present");
        db::add_line_full(
            state.store.conn(),
            &visit_id,
            &service,
            "Dr A",
            "this_visit",
            "",
            "",
            0,
        )
        .expect("legacy drug line");
        state.sign_consult().expect("sign");

        state.open_station(Station::Counter);
        let drug = state
            .lines
            .iter()
            .find(|line| line.kind == "drug")
            .cloned()
            .expect("drug line");
        state.selected = vec![drug.id.clone()];
        state.tender = "3500".to_owned();
        state.take_payment().expect("pay");
        let drug = state
            .lines
            .iter()
            .find(|line| line.kind == "drug")
            .cloned()
            .expect("drug line");
        state.give_medicine(&drug).expect("give");

        let lines = db::lines(state.store.conn(), &visit_id).expect("lines");
        assert!(
            lines.iter().all(|line| line.delivered_at.is_some()),
            "the zero-quantity drug line is delivered"
        );
        let encounter = db::fhir::encounter_by_visit(state.store.conn(), &visit_id)
            .expect("query")
            .expect("present");
        assert_eq!(encounter.status, "completed");
    }

    #[test]
    fn settings_is_owner_only() {
        assert!(ModuleId::all_modules().contains(&ModuleId::Settings));
        assert!(Station::for_role(Role::Owner).contains(&Station::Settings));
        for role in [Role::Front, Role::Clinician, Role::Lab, Role::Pharmacy] {
            assert!(
                !Station::for_role(role).contains(&Station::Settings),
                "settings is a configuration station, not a clinical one"
            );
        }
    }

    #[test]
    fn configured_thresholds_change_the_saved_high_flag() {
        let (mut state, _patient, _visit_id) = doctor_with_patient();
        state.settings.vitals.systolic_high = 150.0;
        let encounter = state.board[0].clone();
        state.open_drawer(&encounter.id).expect("drawer");

        state.triage_sys = "145".to_owned();
        state.save_triage().expect("save");
        let observations =
            db::fhir::observations(state.store.conn(), &encounter.id, "vital-signs").expect("obs");
        let sys = observations
            .iter()
            .find(|o| o.code == "BP_SYS")
            .expect("systolic observation");
        assert_eq!(sys.abnormal_flag, "", "145 is under the configured 150");

        state.triage_sys = "151".to_owned();
        state.save_triage().expect("save again");
        let observations =
            db::fhir::observations(state.store.conn(), &encounter.id, "vital-signs").expect("obs");
        assert!(
            observations
                .iter()
                .any(|o| o.code == "BP_SYS" && o.abnormal_flag == "H"),
            "the configured threshold drives the saved flag"
        );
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
