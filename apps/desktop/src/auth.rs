//! Staff identity: who is on duty, which hats they may wear, and how they
//! prove it. Ported from the POS till's `auth.rs` — same Argon2id policy,
//! same lockout ladder, same recovery-code shape, same lock screen built on
//! ui-kit's login primitives. The differences are Clinic's: five hats
//! instead of a cashier/manager/owner ladder, and several hats per person
//! (a doctor who also mans Lab, Pharmacy and the front desk keeps one PIN).
//!
//! The lock screen is not a modal over the workspace: yesterday's patients
//! must not stay legible behind it.

use std::time::{SystemTime, UNIX_EPOCH};

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};

use ui_kit::components;
use ui_kit::components::login;
use ui_kit::theme;
use ui_kit::tokens::{RADII, SPACING, TYPE};
use ui_shell::egui;

use crate::db;
use crate::state::{Role, State};

const TILE_HEIGHT: f32 = 92.0;
const KEY_WIDTH: f32 = 64.0;
const KEY_HEIGHT: f32 = 52.0;
const SURFACE_PAD: i8 = 24;

// ---------------------------------------------------------------------------
// Credential kinds. The shape decides which keyboard a screen shows, not how
// the secret is stored — the hash is the same either way.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CredentialKind {
    /// Six digits.
    Pin,
    /// The owner's password: long, and nothing else.
    Password,
}

/// A PIN is exactly this many digits.
pub const PIN_DIGITS: usize = 6;

/// How short the owner's password may be. Eight is a floor, not a
/// recommendation: length is what costs a guesser, and the lockout stops
/// the guessing.
pub const PASSWORD_MIN: usize = 8;

impl CredentialKind {
    pub fn key(self) -> &'static str {
        match self {
            CredentialKind::Pin => "pin",
            CredentialKind::Password => "password",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "pin" => Some(CredentialKind::Pin),
            "password" => Some(CredentialKind::Password),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CredentialKind::Pin => "PIN",
            CredentialKind::Password => "Password",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            CredentialKind::Pin => "6 digits",
            CredentialKind::Password => "Your password",
        }
    }

    pub fn validate(self, secret: &str) -> Result<(), &'static str> {
        match self {
            CredentialKind::Pin => {
                if secret.len() != PIN_DIGITS || !secret.bytes().all(|b| b.is_ascii_digit()) {
                    return Err("A PIN is exactly six digits.");
                }
                Ok(())
            }
            CredentialKind::Password => {
                if secret.chars().count() < PASSWORD_MIN {
                    return Err("Use at least 8 characters. Length beats symbols.");
                }
                Ok(())
            }
        }
    }
}

impl Role {
    /// The credential shape a person holding this hat signs in with. Only
    /// the owner (one account, created at setup) gets a password; everyone
    /// the owner adds gets a generated PIN. Not a security boundary — the
    /// hash is the same either way.
    pub fn credential_kind(self) -> CredentialKind {
        match self {
            Role::Owner => CredentialKind::Password,
            _ => CredentialKind::Pin,
        }
    }
}

// ---------------------------------------------------------------------------
// Hashing: Argon2id at the OWASP minimum (19 MiB, two passes, one lane).
// Parameters live inside the stored PHC string, so they can move later
// without a migration.
// ---------------------------------------------------------------------------

const MEMORY_KIB: u32 = 19 * 1024;
const PASSES: u32 = 2;
const LANES: u32 = 1;

fn argon2() -> Argon2<'static> {
    let params = Params::new(MEMORY_KIB, PASSES, LANES, None)
        .expect("the OWASP Argon2id parameters are in range");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0_u8; N];
    getrandom::fill(&mut bytes).expect("the OS random source is available");
    bytes
}

/// A fresh six-digit PIN, uniform over the whole space. The owner never
/// invents one: an invented PIN is a birthday, a phone number, or 123456.
pub fn generate_pin() -> String {
    const SPACE: u32 = 1_000_000;
    let limit = u32::MAX - (u32::MAX % SPACE);
    loop {
        let value = u32::from_le_bytes(random_bytes::<4>());
        if value < limit {
            return format!("{:0width$}", value % SPACE, width = PIN_DIGITS);
        }
    }
}

/// Hash a secret into a PHC string, which is what the database stores.
pub fn hash(secret: &str) -> anyhow::Result<String> {
    let salt = SaltString::encode_b64(&random_bytes::<16>())
        .map_err(|err| anyhow::anyhow!("could not build a salt: {err}"))?;
    Ok(argon2()
        .hash_password(secret.as_bytes(), &salt)
        .map_err(|err| anyhow::anyhow!("could not hash the secret: {err}"))?
        .to_string())
}

/// Check a secret against a stored PHC string. A malformed stored hash is a
/// refusal, not a crash: the only useful answer is "that is not the PIN".
pub fn verify(secret: &str, stored: &str) -> bool {
    match PasswordHash::new(stored) {
        Ok(parsed) => argon2().verify_password(secret.as_bytes(), &parsed).is_ok(),
        Err(error) => {
            eprintln!("a stored credential is not a PHC string: {error}");
            false
        }
    }
}

// ---------------------------------------------------------------------------
// Lockout: five free tries, then a wait that doubles to a quarter hour.
// ---------------------------------------------------------------------------

pub const FREE_ATTEMPTS: u32 = 5;

const LOCK_BASE_SECONDS: u64 = 30;
const LOCK_MAX_SECONDS: u64 = 15 * 60;

pub fn lock_seconds(failures: u32) -> Option<u64> {
    let extra = failures.checked_sub(FREE_ATTEMPTS)?;
    let seconds = LOCK_BASE_SECONDS << extra.min(5);
    Some(seconds.min(LOCK_MAX_SECONDS))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Denied {
    Wrong { failures: u32 },
    Locked { seconds: u64 },
    Inactive,
}

impl Denied {
    pub fn message(self, user: &db::User) -> String {
        match self {
            Denied::Wrong { failures } => match FREE_ATTEMPTS.saturating_sub(failures) {
                0 => "Wrong. One more and we will make you wait.".to_owned(),
                1 => "Wrong. One try left.".to_owned(),
                _ => format!("Wrong {}.", user.kind.label().to_lowercase()),
            },
            Denied::Locked { seconds } => format!("Too many tries. Wait {seconds}s."),
            Denied::Inactive => "That account is switched off.".to_owned(),
        }
    }
}

/// Seconds since the epoch: how `login_attempts` stores a lock. Wall-clock
/// on purpose — the lock must survive the app closing, and it never syncs.
pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs() as i64)
        .unwrap_or(0)
}

/// Verify a secret, counting failures and enforcing the lockout.
pub fn attempt(conn: &rusqlite::Connection, user: &db::User, secret: &str) -> Result<(), Denied> {
    if !user.active {
        return Err(Denied::Inactive);
    }
    let Some(stored) = &user.credential else {
        return Err(Denied::Inactive);
    };
    let now = unix_now();
    let (failures, locked_until) = db::staff::attempts(conn, &user.id);
    if let Some(until) = locked_until {
        if until > now {
            return Err(Denied::Locked {
                seconds: (until - now) as u64,
            });
        }
    }
    if verify(secret, stored) {
        db::staff::clear_attempts(conn, &user.id);
        return Ok(());
    }
    let failures = failures.saturating_add(1);
    let lock = lock_seconds(failures);
    db::staff::record_attempt(conn, &user.id, failures, lock.map(|s| now + s as i64));
    match lock {
        Some(seconds) => Err(Denied::Locked { seconds }),
        None => Err(Denied::Wrong { failures }),
    }
}

pub fn locked_for(conn: &rusqlite::Connection, staff_id: &str) -> Option<u64> {
    let (_, until) = db::staff::attempts(conn, staff_id);
    let until = until?;
    let now = unix_now();
    (until > now).then(|| (until - now) as u64)
}

// ---------------------------------------------------------------------------
// The one-time recovery code, stored hashed under a `meta` key and rotated
// on every use, so the paper in the drawer is never valid twice.
// ---------------------------------------------------------------------------

pub const RECOVERY_KEY: &str = "recovery_code";

const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const CODE_BYTES: usize = 16;
const CODE_GROUP: usize = 5;

pub fn new_recovery_code() -> String {
    let raw = base32(&random_bytes::<CODE_BYTES>());
    raw.chars()
        .enumerate()
        .flat_map(|(index, ch)| {
            let dash = (index > 0 && index % CODE_GROUP == 0).then_some('-');
            dash.into_iter().chain(std::iter::once(ch))
        })
        .collect()
}

pub fn normalise_code(input: &str) -> String {
    input
        .chars()
        .filter_map(|ch| match ch.to_ascii_uppercase() {
            'I' | 'L' => Some('1'),
            'O' => Some('0'),
            ch if ALPHABET.contains(&(ch as u8)) => Some(ch),
            _ => None,
        })
        .collect()
}

fn base32(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(CODE_BYTES * 2);
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for byte in bytes {
        buffer = (buffer << 8) | u32::from(*byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(ALPHABET[((buffer >> bits) & 0x1f) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(ALPHABET[((buffer << (5 - bits)) & 0x1f) as usize] as char);
    }
    out
}

// ---------------------------------------------------------------------------
// The lock screen: a stage, not a form. Brand on top, one elevated surface,
// a quiet footer. While it is up the workspace does not exist.
// ---------------------------------------------------------------------------

fn modal(ctx: &egui::Context, id: egui::Id) -> egui::Modal {
    egui::Modal::new(id).frame(
        egui::Frame::popup(&ctx.global_style())
            .inner_margin(egui::Margin::same(SPACING.xl as i8))
            .corner_radius(egui::CornerRadius::same(RADII.lg as u8)),
    )
}

fn hat_word(user: &db::User) -> String {
    if user.hats.len() > 1 {
        format!("{} · +{} hats", user.role.label(), user.hats.len() - 1)
    } else {
        user.role.label().to_owned()
    }
}

fn role_pill(ui: &mut egui::Ui, hat: Role) {
    let palette = theme::current(ui.ctx());
    egui::Frame {
        inner_margin: egui::Margin {
            left: 8,
            right: 8,
            top: 3,
            bottom: 3,
        },
        fill: egui::Color32::from(palette.accent_soft),
        corner_radius: egui::CornerRadius::same(RADII.pill as u8),
        ..Default::default()
    }
    .show(ui, |ui| {
        ui.label(
            egui::RichText::new(hat.label())
                .size(TYPE.small)
                .color(egui::Color32::from(palette.accent_ink())),
        );
    });
}

fn stage_wash(ui: &egui::Ui) {
    let accent = theme::current(ui.ctx()).accent;
    let center = ui.max_rect().center() + egui::vec2(0.0, -60.0);
    for radius in [300.0_f32, 190.0, 90.0] {
        ui.painter().circle_filled(
            center,
            radius,
            egui::Color32::from_rgba_unmultiplied(accent.r, accent.g, accent.b, 8),
        );
    }
}

fn brand_lockup(ui: &mut egui::Ui) {
    ui.vertical(|ui| {
        ui.label(components::semibold("Zedko Clinic").size(TYPE.heading));
        components::caption(ui, "Everyone signs in. Everything stays on this PC.");
    });
}

pub fn lock_screen(ui: &mut egui::Ui, state: &mut State) {
    stage_wash(ui);
    let wide = ui.available_width() >= 900.0;
    let width: f32 = if wide { 1040.0 } else { 560.0 };
    let width = width.min(ui.available_width() - SPACING.lg * 2.0);
    let height = if wide { 760.0 } else { 620.0 };
    let top = if wide {
        ((ui.available_height() - height) * 0.5).max(SPACING.sm)
    } else {
        SPACING.lg
    };
    ui.add_space(top);

    ui.horizontal_top(|ui| {
        ui.add_space(((ui.available_width() - width) * 0.5).max(0.0));
        ui.vertical(|ui| {
            ui.set_width(width);
            brand_lockup(ui);
            ui.add_space(SPACING.xl);
            login::elevated_surface(ui, if wide { SURFACE_PAD } else { 16 }, |ui| {
                if state.setup.code.is_some() {
                    setup_code_card(ui, state);
                } else if !state.owner_set_up() {
                    setup_card(ui, state);
                } else if state.recovery.is_some() {
                    recovery_card(ui, state);
                } else {
                    sign_in_card(ui, state);
                }
            });
            if state.setup.code.is_none() && state.owner_set_up() && state.recovery.is_none() {
                footer(ui, state);
            }
        });
    });
}

fn footer(ui: &mut egui::Ui, state: &mut State) {
    ui.add_space(SPACING.sm);
    ui.horizontal(|ui| {
        if crate::modules::quiet_button(ui, "Forgot owner password?").clicked() {
            state.start_recovery();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let palette = theme::current(ui.ctx());
            ui.label(
                egui::RichText::new("local only · no cloud")
                    .size(TYPE.small)
                    .color(egui::Color32::from(palette.text_muted)),
            );
        });
    });
}

fn people_panel(ui: &mut egui::Ui, state: &State, pick: &mut Option<String>, compact: bool) {
    let palette = theme::current(ui.ctx());
    ui.label(components::semibold("Who's on duty?").size(if compact {
        TYPE.heading
    } else {
        TYPE.kpi
    }));
    ui.add_space(SPACING.xs);
    components::caption(
        ui,
        "Pick your name, then enter your PIN. Signing in opens your hat.",
    );
    ui.add_space(SPACING.lg);

    let columns = if ui.available_width() >= 480.0 {
        3
    } else if ui.available_width() >= 300.0 {
        2
    } else {
        1
    };
    let gap = SPACING.sm;
    let tile_width = (ui.available_width() - gap * ((columns - 1) as f32)) / columns as f32;
    let mut drawn = 0usize;

    egui::Grid::new("clinic_staff_tiles")
        .num_columns(columns)
        .spacing(egui::vec2(gap, gap))
        .show(ui, |ui| {
            for user in &state.users {
                if !user.active || user.credential.is_none() {
                    continue;
                }
                let selected = state.sign_in.user_id.as_deref() == Some(user.id.as_str());
                let colors = if selected {
                    login::AvatarColors {
                        fill: palette.accent,
                        ink: palette.accent_text,
                    }
                } else {
                    login::AvatarColors {
                        fill: palette.accent_soft,
                        ink: palette.accent_ink(),
                    }
                };
                let height = if compact { 64.0 } else { TILE_HEIGHT };
                if login::person_tile(
                    ui,
                    &user.name,
                    &hat_word(user),
                    colors,
                    selected,
                    tile_width,
                    height,
                )
                .clicked()
                {
                    *pick = Some(user.id.clone());
                }
                drawn += 1;
                if drawn.is_multiple_of(columns) {
                    ui.end_row();
                }
            }
        });
    if drawn == 0 {
        components::caption(
            ui,
            "Nobody has a PIN yet. Sign in as the owner and add staff in Settings.",
        );
    }
}

fn credential_panel(
    ui: &mut egui::Ui,
    state: &mut State,
    kind: Option<CredentialKind>,
    submit: &mut bool,
    compact: bool,
) {
    let palette = theme::current(ui.ctx());
    let Some(kind) = kind else {
        ui.add_space(48.0);
        ui.vertical_centered(|ui| {
            ui.label(
                egui::RichText::new("Choose your name to continue.")
                    .size(TYPE.body)
                    .color(egui::Color32::from(palette.text_muted)),
            );
        });
        return;
    };
    let user = state
        .users
        .iter()
        .find(|user| state.sign_in.user_id.as_deref() == Some(user.id.as_str()))
        .cloned();
    let Some(user) = user else {
        return;
    };

    ui.horizontal(|ui| {
        login::avatar(
            ui,
            &user.name,
            56.0,
            login::AvatarColors {
                fill: palette.accent,
                ink: palette.accent_text,
            },
        );
        ui.add_space(SPACING.sm);
        ui.vertical(|ui| {
            ui.label(components::semibold(&user.name).size(TYPE.heading));
            role_pill(ui, user.role);
        });
    });
    ui.add_space(SPACING.lg);
    components::field_label(ui, kind.label());

    let locked = state
        .sign_in
        .locked_until
        .is_some_and(|until| until > unix_now());
    if !locked && state.sign_in.error.is_some() && state.sign_in.locked_until.is_some() {
        state.sign_in.error = None;
    }

    match kind {
        CredentialKind::Pin => {
            let mut typed = String::new();
            let mut backspace = false;
            ui.input(|input| {
                for event in &input.events {
                    match event {
                        egui::Event::Text(text) => {
                            typed.extend(text.chars().filter(|ch| ch.is_ascii_digit()));
                        }
                        egui::Event::Key {
                            key: egui::Key::Backspace,
                            pressed: true,
                            ..
                        }
                        | egui::Event::Key {
                            key: egui::Key::Delete,
                            pressed: true,
                            ..
                        } => backspace = true,
                        _ => {}
                    }
                }
            });
            let mut changed = false;
            for ch in typed.chars() {
                if state.sign_in.secret.len() < PIN_DIGITS {
                    state.sign_in.secret.push(ch);
                    changed = true;
                }
            }
            if backspace {
                state.sign_in.secret.pop();
                changed = true;
            }
            if changed {
                state.sign_in.error = None;
            }

            ui.add_space(SPACING.xs);
            login::pin_dots(
                ui,
                state.sign_in.secret.len(),
                PIN_DIGITS,
                palette.accent,
                palette.border_strong,
            );
            ui.add_space(SPACING.sm);
            if let Some(error) = &state.sign_in.error {
                login::notice(ui, error, login::NoticeTone::Danger);
            } else if let Some(seconds) = locked_seconds(&state.sign_in.locked_until) {
                login::notice(
                    ui,
                    &format!("Too many tries. Try again in {seconds}s."),
                    login::NoticeTone::Warning,
                );
            }
            ui.add_space(SPACING.md);

            if let Some(key) = login::pin_pad(
                ui,
                !locked,
                KEY_WIDTH,
                if compact { 44.0 } else { KEY_HEIGHT },
            ) {
                match key {
                    login::PadInput::Digit(ch) => {
                        if state.sign_in.secret.len() < PIN_DIGITS {
                            state.sign_in.secret.push(ch);
                        }
                    }
                    login::PadInput::Clear => state.sign_in.secret.clear(),
                    login::PadInput::Backspace => {
                        state.sign_in.secret.pop();
                    }
                }
                state.sign_in.error = None;
            }

            let ready = !locked
                && state.sign_in.error.is_none()
                && state.sign_in.secret.len() == PIN_DIGITS;
            ui.add_space(SPACING.md);
            if login::wide_primary(ui, "Sign in", ready, 44.0).clicked() {
                *submit = true;
            }
            if ready {
                *submit = true;
            }
        }
        CredentialKind::Password => {
            let width = ui.available_width().min(320.0);
            let response =
                crate::modules::secret_field(ui, &mut state.sign_in.secret, kind.hint(), width);
            if state.sign_in.focus {
                response.request_focus();
                state.sign_in.focus = false;
            }
            let entered = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_space(SPACING.sm);
            if let Some(error) = &state.sign_in.error {
                login::notice(ui, error, login::NoticeTone::Danger);
            } else if let Some(seconds) = locked_seconds(&state.sign_in.locked_until) {
                login::notice(
                    ui,
                    &format!("Too many tries. Try again in {seconds}s."),
                    login::NoticeTone::Warning,
                );
            }
            ui.add_space(SPACING.md);
            if (login::wide_primary(ui, "Sign in", !locked, 44.0).clicked() || entered) && !locked {
                *submit = true;
            }
        }
    }
}

fn sign_in_card(ui: &mut egui::Ui, state: &mut State) {
    let wide = ui.available_width() >= 760.0;
    let compact = !wide;
    let mut pick = None;
    let mut submit = false;
    let kind = state.selected_kind();

    if wide {
        ui.horizontal_top(|ui| {
            let left = (ui.available_width() * 0.56).max(320.0);
            ui.allocate_ui_with_layout(
                egui::vec2(left, ui.available_height()),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.set_width(left);
                    people_panel(ui, state, &mut pick, false);
                },
            );
            ui.add_space(SPACING.lg);
            ui.separator();
            ui.add_space(SPACING.lg);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                credential_panel(ui, state, kind, &mut submit, false);
            });
        });
    } else {
        people_panel(ui, state, &mut pick, compact);
        ui.add_space(SPACING.md);
        ui.separator();
        ui.add_space(SPACING.md);
        credential_panel(ui, state, kind, &mut submit, compact);
    }

    if let Some(id) = pick {
        state.choose_user(&id);
    }
    if submit {
        state.sign_in();
    }
}

fn setup_card(ui: &mut egui::Ui, state: &mut State) {
    ui.label(components::semibold("Set up this clinic").size(TYPE.kpi));
    ui.add_space(SPACING.xs);
    components::caption(
        ui,
        "The owner account is the way back in: it adds staff, hands out hats, \
         and can recover a forgotten password. An owner who also works the \
         counter should add a front-desk account with its own PIN.",
    );

    ui.add_space(SPACING.md);
    components::field_label(ui, "Name");
    let name = crate::modules::text_field(ui, &mut state.setup.name, "e.g. Amina", 280.0);
    if state.setup.focus {
        name.request_focus();
        state.setup.focus = false;
    }

    ui.add_space(SPACING.sm);
    components::field_label(ui, "Password");
    crate::modules::secret_field(
        ui,
        &mut state.setup.password,
        "At least 8 characters",
        280.0,
    );

    ui.add_space(SPACING.sm);
    components::field_label(ui, "Again");
    crate::modules::secret_field(ui, &mut state.setup.confirm, "The same password", 280.0);

    if let Some(error) = &state.setup.error {
        ui.add_space(SPACING.sm);
        ui.label(
            egui::RichText::new(error)
                .size(TYPE.small)
                .color(ui.visuals().error_fg_color),
        );
    }

    ui.add_space(SPACING.md);
    if crate::modules::primary_button(ui, "Create owner").clicked() {
        state.create_owner();
    }
}

fn setup_code_card(ui: &mut egui::Ui, state: &mut State) {
    let code = state.setup.code.clone().unwrap_or_default();
    ui.label(components::semibold("Write this down").size(TYPE.kpi));
    ui.add_space(SPACING.xs);
    components::caption(
        ui,
        "This is the only way back in if the owner's password is forgotten. \
         It is shown once: the clinic keeps a hash of it, not the code itself.",
    );
    ui.add_space(SPACING.md);
    ui.label(
        egui::RichText::new(&code)
            .size(TYPE.body)
            .monospace()
            .strong(),
    );
    ui.add_space(SPACING.md);
    if crate::modules::primary_button(ui, "Written down").clicked() {
        state.acknowledge_code();
    }
}

fn recovery_card(ui: &mut egui::Ui, state: &mut State) {
    let Some(recovery) = state.recovery.as_ref() else {
        return;
    };
    if let Some(code) = recovery.new_code.clone() {
        ui.label(components::semibold("Your new recovery code").size(TYPE.kpi));
        ui.add_space(SPACING.xs);
        components::caption(ui, "The code you just used is spent. This one replaces it.");
        ui.add_space(SPACING.md);
        ui.label(
            egui::RichText::new(&code)
                .size(TYPE.body)
                .monospace()
                .strong(),
        );
        ui.add_space(SPACING.md);
        if crate::modules::primary_button(ui, "Written down").clicked() {
            state.finish_recovery();
        }
        return;
    }

    let mut code = recovery.code.clone();
    let mut password = recovery.password.clone();
    let mut confirm = recovery.confirm.clone();
    let mut cancel = false;
    let mut submit = false;

    ui.label(components::semibold("Recover the owner account").size(TYPE.kpi));
    ui.add_space(SPACING.xs);
    components::caption(
        ui,
        "The recovery code is the one shown when this clinic was set up. It \
         works once, and then it is replaced.",
    );

    ui.add_space(SPACING.md);
    components::field_label(ui, "Recovery code");
    crate::modules::secret_field(ui, &mut code, "XXXXX-XXXXX-XXXXX-XXXXX-XXXXX-X", 320.0);

    ui.add_space(SPACING.sm);
    components::field_label(ui, "New password");
    crate::modules::secret_field(ui, &mut password, "At least 8 characters", 280.0);

    ui.add_space(SPACING.sm);
    components::field_label(ui, "Again");
    crate::modules::secret_field(ui, &mut confirm, "The same password", 280.0);

    if let Some(error) = &recovery.error {
        ui.add_space(SPACING.sm);
        ui.label(
            egui::RichText::new(error)
                .size(TYPE.small)
                .color(ui.visuals().error_fg_color),
        );
    }

    ui.add_space(SPACING.md);
    ui.horizontal(|ui| {
        if crate::modules::primary_button(ui, "Recover").clicked() {
            submit = true;
        }
        if crate::modules::secondary_button(ui, "Cancel").clicked() {
            cancel = true;
        }
    });

    if let Some(draft) = state.recovery.as_mut() {
        draft.code = code;
        draft.password = password;
        draft.confirm = confirm;
    }
    if submit {
        state.recover();
    }
    if cancel {
        state.recovery = None;
        state.sign_in.focus = true;
    }
}

fn locked_seconds(until: &Option<i64>) -> Option<u64> {
    let until = (*until)?;
    let now = unix_now();
    (until > now).then(|| (until - now) as u64)
}

// ---------------------------------------------------------------------------
// Approvals drawn over the action: the owner's secret approves this one
// thing for a minute; the work stays in the doer's name, the waiver in the
// approver's.
// ---------------------------------------------------------------------------

pub fn override_modal(ctx: &egui::Context, state: &mut State) {
    if state.override_request.is_none() {
        return;
    }
    let mut cancel = false;
    let mut submit = false;

    modal(ctx, egui::Id::new("clinic_override")).show(ctx, |ui| {
        ui.set_width(380.0);
        let (error, opening, mut secret, mut pick) = {
            let request = state.override_request.as_ref().expect("open");
            (
                request.error.clone(),
                request.focus,
                request.secret.clone(),
                request.user_id.clone(),
            )
        };
        let who = state
            .session
            .as_ref()
            .map(|s| s.name.as_str())
            .unwrap_or("This account");
        ui.label(components::semibold("The owner is needed").size(TYPE.heading));
        components::caption(
            ui,
            &format!(
                "{who} cannot waive a fee alone. The owner can approve it for \
                 one minute; the visit stays in {who}'s name."
            ),
        );

        ui.add_space(SPACING.md);
        for user in &state.users {
            if !user.active || !user.hats.contains(&Role::Owner) || user.credential.is_none() {
                continue;
            }
            let selected = pick.as_deref() == Some(user.id.as_str());
            let row = format!("{}  ·  {}", user.name, user.role.label());
            if ui.selectable_label(selected, &row).clicked() {
                pick = Some(user.id.clone());
            }
        }

        ui.add_space(SPACING.md);
        let kind = pick
            .as_deref()
            .and_then(|id| state.users.iter().find(|user| user.id == id))
            .map_or(CredentialKind::Password, |user| user.kind);
        components::field_label(ui, kind.label());
        let response = crate::modules::secret_field(ui, &mut secret, kind.hint(), 200.0);
        if opening {
            response.request_focus();
        }
        let entered = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            cancel = true;
        }

        if let Some(error) = &error {
            ui.add_space(SPACING.sm);
            ui.label(
                egui::RichText::new(error)
                    .size(TYPE.small)
                    .color(ui.visuals().error_fg_color),
            );
        }

        ui.add_space(SPACING.md);
        ui.horizontal(|ui| {
            if crate::modules::primary_button(ui, "Approve").clicked() || entered {
                submit = true;
            }
            if crate::modules::secondary_button(ui, "Cancel").clicked() {
                cancel = true;
            }
        });

        if let Some(request) = state.override_request.as_mut() {
            request.user_id = pick;
            request.secret = secret;
            request.focus = false;
        }
    });

    if submit {
        state.approve_override();
    }
    if cancel {
        state.override_request = None;
    }
}

/// Putting on a money hat asks for the person's own PIN again — the clinical
/// hats are one tap in the status bar, the till hats are deliberate.
pub fn hat_switch_modal(ctx: &egui::Context, state: &mut State) {
    if state.hat_switch.is_none() {
        return;
    }
    let mut cancel = false;
    let mut submit = false;

    modal(ctx, egui::Id::new("clinic_hat_switch")).show(ctx, |ui| {
        ui.set_width(340.0);
        let (target, error, opening, mut secret) = {
            let request = state.hat_switch.as_ref().expect("open");
            (
                request.target,
                request.error.clone(),
                request.focus,
                request.secret.clone(),
            )
        };
        let name = state
            .session
            .as_ref()
            .map(|s| s.name.clone())
            .unwrap_or_default();
        ui.label(
            components::semibold(format!("Put on the {} hat", target.label())).size(TYPE.heading),
        );
        components::caption(
            ui,
            &format!(
                "{name}, enter your PIN again. The {} hat sees money.",
                target.label()
            ),
        );
        ui.add_space(SPACING.md);
        let response = crate::modules::secret_field(ui, &mut secret, "Your PIN", 200.0);
        if opening {
            response.request_focus();
        }
        let entered = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            cancel = true;
        }
        if let Some(error) = &error {
            ui.add_space(SPACING.sm);
            ui.label(
                egui::RichText::new(error)
                    .size(TYPE.small)
                    .color(ui.visuals().error_fg_color),
            );
        }
        ui.add_space(SPACING.md);
        ui.horizontal(|ui| {
            if crate::modules::primary_button(ui, &format!("Put on {}", target.label())).clicked()
                || entered
            {
                submit = true;
            }
            if crate::modules::secondary_button(ui, "Cancel").clicked() {
                cancel = true;
            }
        });
        if let Some(request) = state.hat_switch.as_mut() {
            request.secret = secret;
            request.focus = false;
        }
    });

    if submit {
        state.approve_hat_switch();
    }
    if cancel {
        state.hat_switch = None;
    }
}

// ---------------------------------------------------------------------------
// Settings → Staff: the owner delegates hats here. Credentials are never
// shown — the only time a PIN is visible is the moment it is made.
// ---------------------------------------------------------------------------

fn new_pin_card(ui: &mut egui::Ui, state: &mut State) {
    let Some((name, pin)) = state
        .new_pin
        .as_ref()
        .map(|new| (new.name.clone(), new.pin.clone()))
    else {
        return;
    };
    let mut done = false;
    components::card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        components::section_title(ui, &format!("PIN for {name}"));
        components::caption(
            ui,
            "Write it down and hand it over. The clinic keeps only a hash, so \
             this is the last time the digits exist.",
        );
        ui.add_space(SPACING.md);
        ui.label(components::numeric(&pin).size(TYPE.kpi));
        ui.add_space(SPACING.sm);
        ui.horizontal(|ui| {
            if crate::modules::primary_button(ui, "Written down").clicked() {
                done = true;
            }
        });
    });
    ui.add_space(SPACING.lg);
    if done {
        state.new_pin = None;
    }
}

pub fn staff_card(ui: &mut egui::Ui, state: &mut State) {
    new_pin_card(ui, state);

    components::card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        components::caption(
            ui,
            "Every note, payment and dispense is signed by the person who did \
             it, in the hat they wore. Switch an account off rather than \
             deleting it: the history keeps its name.",
        );
        ui.add_space(SPACING.md);

        let mut toggle = None;
        let mut reset = None;
        let mut edit_hats = None;
        for user in &state.users {
            ui.horizontal(|ui| {
                ui.label(components::semibold(&user.name).size(TYPE.body));
                components::caption(ui, &hat_word(user));
                if !user.active {
                    components::caption(ui, "switched off");
                }
                if user.credential.is_none() {
                    components::caption(ui, "no PIN yet");
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if user.role == Role::Owner {
                        components::caption(ui, "the owner account");
                        return;
                    }
                    if crate::modules::quiet_button(ui, "Hats").clicked() {
                        edit_hats = Some(user.id.clone());
                    }
                    let label = if user.active {
                        "Switch off"
                    } else {
                        "Switch on"
                    };
                    if crate::modules::quiet_button(ui, label).clicked() {
                        toggle = Some((user.id.clone(), !user.active));
                    }
                    if crate::modules::quiet_button(ui, "Reset PIN").clicked() {
                        reset = Some(user.id.clone());
                    }
                });
            });
            ui.add_space(SPACING.xs);
        }

        if let Some((id, active)) = toggle {
            state.set_staff_active(&id, active);
        }
        if let Some(id) = reset {
            state.start_reset_pin(&id);
        }
        if let Some(id) = edit_hats {
            state.start_edit_hats(&id);
        }

        if let Some(draft) = state.staff_reset.as_ref() {
            let name = state
                .users
                .iter()
                .find(|user| user.id == draft.user_id)
                .map(|user| user.name.as_str())
                .unwrap_or("this account");
            let mut apply = false;
            let mut cancel = false;
            ui.add_space(SPACING.sm);
            components::caption(ui, &format!("Give {name} a new PIN?"));
            ui.horizontal(|ui| {
                if crate::modules::primary_button(ui, "New PIN").clicked() {
                    apply = true;
                }
                if crate::modules::secondary_button(ui, "Cancel").clicked() {
                    cancel = true;
                }
            });
            if let Some(error) = &draft.error {
                ui.label(
                    egui::RichText::new(error)
                        .size(TYPE.small)
                        .color(ui.visuals().error_fg_color),
                );
            }
            if apply {
                state.reset_pin();
            }
            if cancel {
                state.staff_reset = None;
            }
        }

        if let Some(mut draft) = state.hats_draft.clone() {
            let name = state
                .users
                .iter()
                .find(|user| user.id == draft.user_id)
                .map(|user| user.name.clone())
                .unwrap_or_else(|| "this account".to_owned());
            let mut save = false;
            let mut cancel = false;
            ui.add_space(SPACING.sm);
            components::caption(ui, &format!("Hats for {name} — tap to give or take a hat."));
            ui.horizontal_wrapped(|ui| {
                for hat in [Role::Front, Role::Clinician, Role::Lab, Role::Pharmacy] {
                    let on = draft.hats.contains(&hat);
                    if crate::modules::chip_toggle(ui, hat.label(), on) {
                        if on {
                            draft.hats.retain(|h| *h != hat);
                            if draft.primary == hat {
                                draft.primary = draft.hats.first().copied().unwrap_or(Role::Front);
                            }
                        } else {
                            draft.hats.push(hat);
                            if !draft.hats.contains(&draft.primary) {
                                draft.primary = hat;
                            }
                        }
                    }
                }
            });
            ui.add_space(SPACING.xs);
            ui.horizontal_wrapped(|ui| {
                ui.label("Opens on:");
                for hat in draft.hats.clone() {
                    if ui
                        .selectable_label(draft.primary == hat, hat.label())
                        .clicked()
                    {
                        draft.primary = hat;
                    }
                }
            });
            if let Some(error) = &draft.error {
                ui.label(
                    egui::RichText::new(error)
                        .size(TYPE.small)
                        .color(ui.visuals().error_fg_color),
                );
            }
            ui.horizontal(|ui| {
                if crate::modules::primary_button(ui, "Save hats").clicked() {
                    save = true;
                }
                if crate::modules::secondary_button(ui, "Cancel").clicked() {
                    cancel = true;
                }
            });
            state.hats_draft = Some(draft);
            if save {
                state.save_hats();
            }
            if cancel {
                state.hats_draft = None;
            }
        }
    });

    ui.add_space(SPACING.lg);
    components::section_title(ui, "Add person");

    let mut add = false;
    components::card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        components::caption(
            ui,
            "Front desk checks in and takes money. A clinician sees patients \
             and never sees prices. Lab files results, Pharmacy gives \
             medicine. One person can hold several hats behind one PIN — \
             signing in opens their first hat. The clinic makes a six-digit \
             PIN and shows it once.",
        );
        ui.add_space(SPACING.md);
        ui.horizontal(|ui| {
            components::field_label(ui, "Name");
            crate::modules::text_field(ui, &mut state.staff_draft.name, "e.g. Brian", 220.0);
        });
        ui.add_space(SPACING.sm);
        components::field_label(ui, "Hats");
        ui.horizontal_wrapped(|ui| {
            for hat in [Role::Front, Role::Clinician, Role::Lab, Role::Pharmacy] {
                let on = state.staff_draft.hats.contains(&hat);
                if crate::modules::chip_toggle(ui, hat.label(), on) {
                    if on {
                        state.staff_draft.hats.retain(|h| *h != hat);
                        if state.staff_draft.primary == hat {
                            state.staff_draft.primary = state
                                .staff_draft
                                .hats
                                .first()
                                .copied()
                                .unwrap_or(Role::Front);
                        }
                    } else {
                        state.staff_draft.hats.push(hat);
                    }
                }
            }
        });
        ui.add_space(SPACING.xs);
        ui.horizontal_wrapped(|ui| {
            ui.label("Opens on:");
            for hat in state.staff_draft.hats.clone() {
                if ui
                    .selectable_label(state.staff_draft.primary == hat, hat.label())
                    .clicked()
                {
                    state.staff_draft.primary = hat;
                }
            }
        });

        if let Some(error) = &state.staff_draft.error {
            ui.add_space(SPACING.sm);
            ui.label(
                egui::RichText::new(error)
                    .size(TYPE.small)
                    .color(ui.visuals().error_fg_color),
            );
        }

        ui.add_space(SPACING.sm);
        ui.horizontal(|ui| {
            if crate::modules::primary_button(ui, "Add person").clicked() {
                add = true;
            }
        });
    });
    if add {
        state.add_staff();
    }

    ui.add_space(SPACING.lg);
    components::section_title(ui, "Owner password");
    password_card(ui, state);
}

fn password_card(ui: &mut egui::Ui, state: &mut State) {
    let mut apply = false;
    components::card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        components::caption(
            ui,
            &format!("At least {PASSWORD_MIN} characters. The recovery code is not changed."),
        );
        ui.add_space(SPACING.md);
        ui.horizontal(|ui| {
            components::field_label(ui, "New");
            crate::modules::secret_field(
                ui,
                &mut state.owner_password.password,
                "At least 8 characters",
                240.0,
            );
            ui.add_space(SPACING.sm);
            components::field_label(ui, "Again");
            crate::modules::secret_field(
                ui,
                &mut state.owner_password.confirm,
                "The same password",
                240.0,
            );
        });
        if let Some(error) = &state.owner_password.error {
            ui.label(
                egui::RichText::new(error)
                    .size(TYPE.small)
                    .color(ui.visuals().error_fg_color),
            );
        }
        ui.add_space(SPACING.sm);
        ui.horizontal(|ui| {
            if crate::modules::primary_button(ui, "Change password").clicked() {
                apply = true;
            }
        });
    });
    if apply {
        state.change_owner_password();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_round_trips_through_its_hash() {
        let stored = hash("482913").expect("hash");
        assert!(
            stored.starts_with("$argon2id$"),
            "a PHC string, not a bare hash"
        );
        assert!(verify("482913", &stored));
        assert!(!verify("482914", &stored));
        assert_ne!(stored, hash("482913").expect("hash"));
    }

    #[test]
    fn a_broken_stored_hash_is_a_refusal_not_a_crash() {
        assert!(!verify("482913", "not-a-phc-string"));
    }

    #[test]
    fn the_lockout_starts_at_five_and_doubles() {
        for failures in 0..FREE_ATTEMPTS {
            assert_eq!(lock_seconds(failures), None, "{failures} failures");
        }
        assert_eq!(lock_seconds(5), Some(30));
        assert_eq!(lock_seconds(6), Some(60));
        assert_eq!(lock_seconds(7), Some(120));
        assert_eq!(lock_seconds(50), Some(LOCK_MAX_SECONDS));
    }

    #[test]
    fn a_recovery_code_read_aloud_survives_the_confusions() {
        let code = new_recovery_code();
        assert_eq!(normalise_code(&code).len(), 26, "{code}");
        assert_eq!(normalise_code(&code.to_lowercase()), normalise_code(&code));
        assert_eq!(normalise_code("IL0O"), "1100");
        assert_eq!(normalise_code(""), "");
    }

    #[test]
    fn a_pin_is_six_digits_and_a_password_is_long() {
        assert!(CredentialKind::Pin.validate("123456").is_ok());
        assert!(CredentialKind::Pin.validate("12345").is_err());
        assert!(CredentialKind::Pin.validate("12345a").is_err());
        assert!(
            CredentialKind::Password
                .validate("correct horse battery")
                .is_ok()
        );
        assert!(
            CredentialKind::Password
                .validate(&"x".repeat(PASSWORD_MIN - 1))
                .is_err()
        );
    }

    #[test]
    fn a_generated_pin_is_a_pin() {
        let pins: Vec<String> = (0..16).map(|_| generate_pin()).collect();
        for pin in &pins {
            assert_eq!(pin.len(), PIN_DIGITS, "{pin}");
            assert!(CredentialKind::Pin.validate(pin).is_ok(), "{pin}");
        }
        assert!(pins.iter().any(|pin| pin != &pins[0]));
    }

    #[test]
    fn only_the_owner_signs_in_with_a_password() {
        assert_eq!(Role::Owner.credential_kind(), CredentialKind::Password);
        for role in [Role::Front, Role::Clinician, Role::Lab, Role::Pharmacy] {
            assert_eq!(role.credential_kind(), CredentialKind::Pin, "{role:?}");
        }
    }

    #[test]
    fn hat_keys_round_trip_and_money_hats_are_front_and_owner() {
        for role in Role::ALL {
            assert_eq!(Role::from_key(role.key()), Some(role), "{role:?}");
        }
        assert!(Role::Front.is_money() && Role::Owner.is_money());
        assert!(!Role::Clinician.is_money() && !Role::Lab.is_money() && !Role::Pharmacy.is_money());
    }

    #[test]
    fn a_cashier_hat_locks_sooner_than_the_owner() {
        assert!(Role::Front.idle_timeout() < Role::Owner.idle_timeout());
        assert_eq!(Role::Clinician.idle_timeout(), Role::Front.idle_timeout());
    }
}
