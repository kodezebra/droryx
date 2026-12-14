// Actions are guarded first, then their error handled in a nested block. That
// shape is deliberate: each non-tech action reads as one guarded step.
#![allow(clippy::collapsible_if)]

mod auth;
mod db;
mod discovery;
mod firewall;
mod lan;
mod modules;
mod print;
mod settings;
mod shell;
mod state;
mod sync;
mod theme;

use std::process::ExitCode;
use ui_shell::regions;

fn main() -> ExitCode {
    if let Some(port) = firewall::fix_arg(std::env::args().skip(1)) {
        return firewall::fix_from_elevated(port);
    }
    app_boot::run("clinic", |ctx| {
        let db_path = ctx.data_path("clinic.db");
        let mut store = storage::Store::open(&db_path)?;
        store.claim_application_id(db::APPLICATION_ID)?;
        store.migrate(db::MIGRATIONS)?;
        db::fhir::backfill(store.conn())?;

        let settings_path = ctx.config_path("settings.json");
        let settings: settings::Settings = config::load_or_default(&settings_path)?;
        let theme = settings.theme();
        let state = state::State::new(store, settings, db_path)?;
        let app = shell::ClinicShell::new(state, settings_path);

        regions::run_app(
            "Zedko Clinic",
            theme,
            theme::LIGHT,
            theme::DARK,
            shell::ClinicShell::window(),
            app,
            |ui, app| app.draw(ui),
        )?;
        Ok(())
    })
}
