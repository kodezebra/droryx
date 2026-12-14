//! Whether the host firewall will let another PC reach our change feed.
//!
//! Reading rules and adding them both need administrator rights, so this
//! module never guesses. It reports which firewall is running and offers one
//! button that asks the operating system for its own permission dialog. When
//! that dialog cannot appear, the exact command is shown to copy instead.
//!
//! The shape is POS's: a worker thread owns the slow privileged step, and the
//! UI drains reports once a frame.

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Snapshot {
    #[default]
    Unprobed,
    Clear,
    Allowed(Backend),
    Unknown(Backend),
    /// Windows only: the network is Public, where Private-profile rules do
    /// not apply. The fix is switching the network type, not more rules.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    PublicNetwork(Backend),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    #[cfg_attr(target_os = "windows", allow(dead_code))]
    Firewalld,
    #[cfg_attr(target_os = "windows", allow(dead_code))]
    Ufw,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    Defender,
}

impl Backend {
    pub fn label(self) -> &'static str {
        match self {
            Self::Firewalld => "firewalld",
            Self::Ufw => "ufw",
            Self::Defender => "Windows Defender",
        }
    }
}

impl Snapshot {
    pub fn wants_allow(&self) -> bool {
        matches!(self, Self::Unknown(_) | Self::PublicNetwork(_))
    }

    pub fn command(&self, port: u16, _exe: &str) -> Option<String> {
        match self {
            Self::Unknown(Backend::Firewalld) => Some(format!(
                "sudo firewall-cmd --permanent --add-port={port}/tcp --add-port=5353/udp && \
                 sudo firewall-cmd --reload"
            )),
            Self::Unknown(Backend::Ufw) => Some(format!(
                "sudo ufw allow {port}/tcp && sudo ufw allow 5353/udp"
            )),
            // Windows fixes itself through the elevation helper; there is
            // no command for a clinic to copy.
            Self::Unknown(Backend::Defender) | Self::PublicNetwork(Backend::Defender) => None,
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub snapshot: Snapshot,
    pub busy: bool,
    pub error: Option<String>,
}

enum Report {
    Probed {
        port: u16,
        snapshot: Snapshot,
    },
    Allowed {
        port: u16,
        result: Result<Option<Backend>, String>,
    },
}

pub struct Service {
    tx: Sender<Report>,
    rx: Receiver<Report>,
    port: Option<u16>,
    workers: usize,
    snapshot: Snapshot,
    error: Option<String>,
}

impl Service {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            port: None,
            workers: 0,
            snapshot: Snapshot::Unprobed,
            error: None,
        }
    }

    /// Probe again when sync is switched on or its port moves.
    pub fn sync(&mut self, port: Option<u16>) {
        let port = port.filter(|port| *port != 0);
        if self.port == port {
            return;
        }
        self.port = port;
        self.snapshot = Snapshot::Unprobed;
        self.error = None;
        if let Some(port) = port {
            self.workers += 1;
            let tx = self.tx.clone();
            thread::spawn(move || {
                let snapshot = platform::probe(port);
                let _ = tx.send(Report::Probed { port, snapshot });
            });
        }
    }

    /// Ask the OS to allow the port. The dialog belongs to the operator.
    pub fn allow(&mut self) {
        let Some(port) = self.port else { return };
        if self.workers > 0 {
            return;
        }
        self.error = None;
        self.workers += 1;
        let tx = self.tx.clone();
        thread::spawn(move || {
            let result = platform::request_elevation(port);
            let _ = tx.send(Report::Allowed { port, result });
        });
    }

    pub fn poll(&mut self) {
        for report in self.rx.try_iter() {
            self.workers = self.workers.saturating_sub(1);
            match report {
                Report::Probed { port, snapshot } if self.port == Some(port) => {
                    self.snapshot = snapshot;
                }
                Report::Allowed { port, result } if self.port == Some(port) => match result {
                    Ok(Some(backend)) => {
                        self.snapshot = Snapshot::Allowed(backend);
                        self.error = None;
                    }
                    Ok(None) => {
                        self.snapshot = Snapshot::Clear;
                        self.error = None;
                    }
                    Err(error) => self.error = Some(error),
                },
                _ => {}
            }
        }
    }

    pub fn status(&self) -> Status {
        Status {
            snapshot: self.snapshot.clone(),
            busy: self.workers > 0,
            error: self.error.clone(),
        }
    }
}

/// The hidden switch used by the elevated helper process: `--firewall-fix <port>`.
/// Parsed as plain data so it is testable everywhere, not just on Windows.
pub fn fix_arg(mut args: impl Iterator<Item = String>) -> Option<u16> {
    while let Some(arg) = args.next() {
        if arg == "--firewall-fix" {
            return args.next()?.parse().ok();
        }
    }
    None
}

/// Entry point for the elevated instance. The normal app exits here before
/// opening a database or a window; this one only writes the rules and leaves.
#[cfg(target_os = "windows")]
pub fn fix_from_elevated(port: u16) -> std::process::ExitCode {
    match platform::apply(port) {
        Ok(_) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("DrOryx could not allow sync through Windows Firewall: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn fix_from_elevated(_port: u16) -> std::process::ExitCode {
    std::process::ExitCode::SUCCESS
}

#[cfg(target_os = "linux")]
mod platform {
    use std::io::Read;
    use std::process::{Command, Output, Stdio};
    use std::thread;
    use std::time::{Duration, Instant};

    use super::{Backend, Snapshot};

    pub(super) fn probe(_port: u16) -> Snapshot {
        if firewalld_present() {
            Snapshot::Unknown(Backend::Firewalld)
        } else if ufw_enabled() {
            Snapshot::Unknown(Backend::Ufw)
        } else {
            Snapshot::Clear
        }
    }

    pub(super) fn allow(port: u16) -> Result<Option<Backend>, String> {
        if firewalld_present() {
            let zone = firewalld_zone().unwrap_or_else(|| "public".to_owned());
            elevate(
                "firewall-cmd",
                &[
                    "--permanent".to_owned(),
                    format!("--zone={zone}"),
                    format!("--add-port={port}/tcp"),
                    "--add-port=5353/udp".to_owned(),
                ],
            )?;
            elevate("firewall-cmd", &["--reload".to_owned()])?;
            return Ok(Some(Backend::Firewalld));
        }
        if ufw_enabled() {
            elevate("ufw", &["allow".to_owned(), format!("{port}/tcp")])?;
            elevate("ufw", &["allow".to_owned(), "5353/udp".to_owned()])?;
            return Ok(Some(Backend::Ufw));
        }
        Ok(None)
    }

    pub(super) fn request_elevation(port: u16) -> Result<Option<Backend>, String> {
        allow(port)
    }

    fn elevate(program: &str, args: &[String]) -> Result<(), String> {
        let mut child = Command::new("pkexec")
            .arg(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    "pkexec is not installed. Copy the command below into a terminal.".to_owned()
                } else {
                    format!("Could not ask for permission: {error}")
                }
            })?;

        let deadline = Instant::now() + Duration::from_secs(120);
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(100)),
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(
                        "The password prompt was not answered. Copy the command below.".to_owned(),
                    );
                }
                Err(error) => return Err(format!("Could not ask for permission: {error}")),
            }
        };
        let mut stderr = String::new();
        if let Some(mut pipe) = child.stderr.take() {
            let _ = pipe.read_to_string(&mut stderr);
        }
        if status.success() {
            return Ok(());
        }
        let message = stderr.trim();
        if !message.is_empty() {
            return Err(message.to_owned());
        }
        Err(match status.code() {
            Some(126) => "Permission was dismissed.".to_owned(),
            Some(127) => "Permission was refused.".to_owned(),
            Some(code) => format!("The firewall command failed with exit code {code}."),
            None => "The firewall command was stopped.".to_owned(),
        })
    }

    fn firewalld_present() -> bool {
        command("systemctl", &["is-active", "firewalld"]).is_some_and(|out| out.trim() == "active")
    }

    fn firewalld_zone() -> Option<String> {
        command("firewall-cmd", &["--get-default-zone"]).map(|out| out.trim().to_owned())
    }

    fn ufw_enabled() -> bool {
        let Ok(config) = std::fs::read_to_string("/etc/ufw/ufw.conf") else {
            return false;
        };
        config.lines().any(|line| line.trim() == "ENABLED=yes")
            && command("systemctl", &["is-active", "ufw"]).is_some_and(|out| out.trim() == "active")
    }

    fn command(program: &str, args: &[&str]) -> Option<String> {
        let Output { status, stdout, .. } = Command::new(program).args(args).output().ok()?;
        status
            .success()
            .then(|| String::from_utf8_lossy(&stdout).into_owned())
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use std::ffi::OsString;
    use std::path::Path;
    use std::process::Command;
    use std::thread;
    use std::time::{Duration, Instant};

    use windows_firewall::{
        Action, Address, AddressKeyword, Direction, FirewallRule, Port, Profile, Protocol,
        add_rule_or_update, get_rule, remove_rule,
    };

    use super::{Backend, Snapshot};

    const SYNC_RULE: &str = "DrOryx LAN Sync";
    const DISCOVERY_RULE: &str = "DrOryx Discovery";
    const DISCOVERY_PORT: u16 = 5353;

    /// A rule is ours only when it names the running exe, allows traffic, and
    /// covers the right port. Profile is deliberately not checked: the rules
    /// are installed for all profiles, so Public Wi-Fi needs no extra step.
    fn rule_matches(
        name: &str,
        port: u16,
        protocol: Protocol,
        exe: &Path,
        local_subnet: bool,
    ) -> bool {
        let Ok(rule) = get_rule(name) else {
            return false;
        };
        if !*rule.enabled()
            || *rule.action() != Action::Allow
            || rule.protocol().as_ref() != Some(&protocol)
        {
            return false;
        }
        if !rule
            .application_name()
            .as_deref()
            .is_some_and(|path| path.eq_ignore_ascii_case(&exe.to_string_lossy()))
        {
            return false;
        }
        if !rule
            .local_ports()
            .as_ref()
            .is_some_and(|ports| ports.contains(&Port::from(port)))
        {
            return false;
        }
        if local_subnet {
            let wanted = Address::Keyword(AddressKeyword::LocalSubnet);
            return rule
                .remote_addresses()
                .as_ref()
                .is_some_and(|addresses| addresses.contains(&wanted));
        }
        true
    }

    pub(super) fn probe(port: u16) -> Snapshot {
        let exe = std::env::current_exe().ok();
        let sync = exe
            .as_deref()
            .is_some_and(|exe| rule_matches(SYNC_RULE, port, Protocol::Tcp, exe, true));
        let discovery = exe.as_deref().is_some_and(|exe| {
            rule_matches(DISCOVERY_RULE, DISCOVERY_PORT, Protocol::Udp, exe, false)
        });
        if sync && discovery {
            Snapshot::Allowed(Backend::Defender)
        } else if network_is_public() {
            Snapshot::PublicNetwork(Backend::Defender)
        } else {
            Snapshot::Unknown(Backend::Defender)
        }
    }

    fn network_is_public() -> bool {
        let Ok(output) = Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "(Get-NetConnectionProfile -ErrorAction SilentlyContinue | Select-Object -First 1).NetworkCategory",
            ])
            .output()
        else {
            return false;
        };
        String::from_utf8_lossy(&output.stdout).trim() == "Public"
    }

    /// Write the two rules for the running exe. Called by the elevated
    /// `--firewall-fix` process, never by the UI thread.
    pub(super) fn apply(port: u16) -> Result<Option<Backend>, String> {
        let exe = std::env::current_exe()
            .map_err(|error| format!("Could not find this program: {error}"))?
            .to_string_lossy()
            .into_owned();
        let sync = FirewallRule::builder()
            .name(SYNC_RULE)
            .description("DrOryx LAN sync (local network)")
            .direction(Direction::In)
            .enabled(true)
            .action(Action::Allow)
            .application_name(exe.clone())
            .protocol(Protocol::Tcp)
            .local_ports([port])
            .remote_addresses([Address::Keyword(AddressKeyword::LocalSubnet)])
            .profiles(Profile::All)
            .build();
        let discovery = FirewallRule::builder()
            .name(DISCOVERY_RULE)
            .description("DrOryx nearby-PC discovery (local network)")
            .direction(Direction::In)
            .enabled(true)
            .action(Action::Allow)
            .application_name(exe)
            .protocol(Protocol::Udp)
            .local_ports([DISCOVERY_PORT])
            .profiles(Profile::All)
            .build();
        add_rule_or_update(&sync).map_err(|error| format!("Could not allow sync: {error}"))?;
        add_rule_or_update(&discovery)
            .map_err(|error| format!("Could not allow discovery: {error}"))?;
        // Rule name used by older builds; leave nothing stale behind.
        let _ = remove_rule("DrOryx");
        Ok(Some(Backend::Defender))
    }

    /// Ask Windows to run our own exe as administrator with the fix switch,
    /// then wait for the rules to appear. No shell script, no command copying.
    pub(super) fn request_elevation(port: u16) -> Result<Option<Backend>, String> {
        if win_desktop_utils::is_elevated().unwrap_or(false) {
            return apply(port);
        }
        let exe = std::env::current_exe()
            .map_err(|error| format!("Could not find this program: {error}"))?;
        let args = [
            OsString::from("--firewall-fix"),
            OsString::from(port.to_string()),
        ];
        win_desktop_utils::run_as_admin(&exe, &args)
            .map_err(|error| format!("Windows could not ask for permission: {error}"))?;
        let deadline = Instant::now() + Duration::from_secs(90);
        loop {
            if matches!(probe(port), Snapshot::Allowed(_)) {
                return Ok(Some(Backend::Defender));
            }
            if Instant::now() >= deadline {
                return Err(
                    "Windows did not confirm the firewall change. Check that the permission was granted."
                        .to_owned(),
                );
            }
            thread::sleep(Duration::from_millis(400));
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
mod platform {
    use super::{Backend, Snapshot};
    pub(super) fn probe(_port: u16) -> Snapshot {
        Snapshot::Unknown(Backend::Defender)
    }
    pub(super) fn allow(_port: u16) -> Result<Option<Backend>, String> {
        Ok(None)
    }

    pub(super) fn request_elevation(_port: u16) -> Result<Option<Backend>, String> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_elevation_switch_parses_its_port() {
        assert_eq!(
            super::fix_arg(["--firewall-fix", "47832"].into_iter().map(str::to_owned)),
            Some(47_832)
        );
        assert_eq!(
            super::fix_arg(["other".to_owned(), "--firewall-fix".to_owned()].into_iter()),
            None
        );
    }

    #[test]
    fn a_running_firewall_offers_the_button_and_a_fallback() {
        let snapshot = Snapshot::Unknown(Backend::Firewalld);
        assert!(snapshot.wants_allow());
        let command = snapshot.command(47832, "exe").expect("fallback");
        assert!(command.contains("47832/tcp"));
        assert!(!Snapshot::Allowed(Backend::Ufw).wants_allow());
        // Windows has no command to copy: the fix is one elevation.
        assert!(
            Snapshot::Unknown(Backend::Defender)
                .command(47832, "exe")
                .is_none()
        );
        assert!(Snapshot::PublicNetwork(Backend::Defender).wants_allow());
    }
}
