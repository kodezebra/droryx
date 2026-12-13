//! Sync preferences, stored inside `settings.json` beside the letterhead.

use serde::{Deserialize, Serialize};

pub const DEFAULT_PORT: u16 = 47_832;

/// The four fields an operator types when adding another PC.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PeerDraft {
    pub name: String,
    pub host: String,
    pub port: String,
    pub token: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncConfig {
    /// Off until the clinic turns it on. The local database always works.
    pub enabled: bool,
    /// What another PC sees in its peer list.
    pub device_name: String,
    /// The code another PC types to pull from this one.
    pub sync_token: String,
    /// The port the LAN listener binds.
    pub port: u16,
}

impl SyncConfig {
    pub fn ensure_token(&mut self) -> bool {
        if lan_http::pairing::is_valid(&self.sync_token) {
            return false;
        }
        self.sync_token = lan_http::pairing::generate();
        !self.sync_token.is_empty()
    }

    pub fn name(&self) -> &str {
        let name = self.device_name.trim();
        if name.is_empty() { "Clinic" } else { name }
    }

    pub fn port(&self) -> u16 {
        if self.port == 0 {
            DEFAULT_PORT
        } else {
            self.port
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_made_once_and_kept() {
        let mut config = SyncConfig::default();
        assert!(config.ensure_token());
        let token = config.sync_token.clone();
        assert!(lan_http::pairing::is_valid(&token));
        assert!(!config.ensure_token());
        assert_eq!(config.sync_token, token);
    }

    #[test]
    fn a_blank_name_still_reads_as_a_clinic() {
        assert_eq!(SyncConfig::default().name(), "Clinic");
    }
}
