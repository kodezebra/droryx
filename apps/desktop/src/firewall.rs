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
    Firewalld,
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
            Self::Unknown(Backend::Defender) | Self::PublicNetwork(Backend::Defender) => {
                // netsh, not the PowerShell cmdlets: the person copying this
                // is usually looking at Command Prompt, where
                // New-NetFirewallRule is "not recognized". netsh exists in
                // every Windows shell (delete lines report "no rules match"
                // on first run — harmless).
                Some(format!(
                    "netsh advfirewall firewall delete rule name=\"DrOryx\"\n\
                     netsh advfirewall firewall delete rule name=\"DrOryx Sync\"\n\
                     netsh advfirewall firewall delete rule name=\"DrOryx Discovery\"\n\
                     netsh advfirewall firewall add rule name=\"DrOryx Sync\" dir=in action=allow protocol=TCP localport={port} profile=private,domain remoteip=localsubnet enable=yes\n\
                     netsh advfirewall firewall add rule name=\"DrOryx Discovery\" dir=in action=allow protocol=UDP localport=5353 profile=private,domain remoteip=localsubnet enable=yes"
                ))
            }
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
            let result = platform::allow(port);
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
    use std::process::Command;

    use super::{Backend, Snapshot};

    pub(super) fn probe(_port: u16) -> Snapshot {
        if rule_enabled("DrOryx Sync") && rule_enabled("DrOryx Discovery") {
            Snapshot::Allowed(Backend::Defender)
        } else if network_is_public() {
            Snapshot::PublicNetwork(Backend::Defender)
        } else {
            Snapshot::Unknown(Backend::Defender)
        }
    }

    /// Ask about a rule's Enabled state through PowerShell's own objects, so
    /// the answer does not depend on the Windows display language the way
    /// scraping `netsh` text ("Enabled: Yes") did.
    fn rule_enabled(name: &str) -> bool {
        powershell_bool(&format!(
            "(Get-NetFirewallRule -DisplayName '{name}' -ErrorAction SilentlyContinue | Select-Object -First 1).Enabled"
        ))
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

    fn powershell_bool(script: &str) -> bool {
        let Ok(output) = Command::new("powershell")
            .args(["-NoProfile", "-Command", script])
            .output()
        else {
            return false;
        };
        output.status.success() && String::from_utf8_lossy(&output.stdout).trim() == "True"
    }

    pub(super) fn allow(port: u16) -> Result<Option<Backend>, String> {
        // One elevated script, one UAC prompt, both rules: delete-then-create
        // keeps reruns idempotent, port rules survive exe updates/moves, and
        // LocalSubnet keeps the opening scoped to this clinic's own LAN.
        let script = format!(
            "$ErrorActionPreference='Stop'\n\
             Remove-NetFirewallRule -DisplayName 'DrOryx Sync','DrOryx','DrOryx Discovery' -ErrorAction SilentlyContinue\n\
             New-NetFirewallRule -DisplayName 'DrOryx Sync' -Direction Inbound -Action Allow -Protocol TCP -LocalPort {port} -Profile Private,Domain -RemoteAddress LocalSubnet\n\
             New-NetFirewallRule -DisplayName 'DrOryx Discovery' -Direction Inbound -Action Allow -Protocol UDP -LocalPort 5353 -Profile Private,Domain -RemoteAddress LocalSubnet\n"
        );
        let path = std::env::temp_dir().join(format!("droryx-firewall-{}.ps1", std::process::id()));
        let run = (|| -> Result<(), String> {
            std::fs::write(&path, &script)
                .map_err(|error| format!("Could not prepare the permission request: {error}"))?;
            let argument = format!(
                "-NoProfile -ExecutionPolicy Bypass -File \"{}\"",
                path.to_string_lossy().replace('"', "")
            );
            let output = Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-Command",
                    &format!(
                        "Start-Process powershell -Verb RunAs -Wait -ArgumentList '{argument}'"
                    ),
                ])
                .output()
                .map_err(|error| format!("Could not ask for permission: {error}"))?;
            if output.status.success() {
                Ok(())
            } else {
                let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
                Err(if message.is_empty() {
                    "Permission was dismissed or the firewall update failed.".to_owned()
                } else {
                    message
                })
            }
        })();
        let _ = std::fs::remove_file(&path);
        // The elevated window closes either way, so success is only real
        // once a fresh probe sees the rules in place.
        run.and_then(|()| match probe(port) {
            Snapshot::Allowed(_) => Ok(Some(Backend::Defender)),
            _ => Err(
                "The firewall rules did not take effect. Try again, or run the command below."
                    .to_owned(),
            ),
        })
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_firewall_offers_the_button_and_a_fallback() {
        let snapshot = Snapshot::Unknown(Backend::Firewalld);
        assert!(snapshot.wants_allow());
        let command = snapshot.command(47832, "exe").expect("fallback");
        assert!(command.contains("47832/tcp"));
        assert!(!Snapshot::Allowed(Backend::Ufw).wants_allow());
        let defender = Snapshot::Unknown(Backend::Defender)
            .command(47832, "exe")
            .expect("fallback");
        // The fallback must run in Command Prompt too, not only PowerShell.
        assert!(
            defender.contains("netsh advfirewall firewall add rule"),
            "{defender}"
        );
        assert!(defender.contains("remoteip=localsubnet"), "{defender}");
        assert!(defender.contains("localport=47832"), "{defender}");
        assert!(Snapshot::PublicNetwork(Backend::Defender).wants_allow());
    }
}
