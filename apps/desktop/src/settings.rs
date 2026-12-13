use money::Currency;
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Option<String>,
    pub clinic_name: Option<String>,
    pub currency: Option<String>,
    pub zoom: Option<f32>,
    /// The lines a clinic puts under its name on paper. Blank means "not set
    /// yet" and leaves the line out rather than printing empty punctuation.
    pub address: String,
    pub phone: String,
    pub tax_number: String,
    /// The closing line on a printed document. Blank still leaves a finished
    /// page; unlike a shop receipt, a clinical document needs no slogan.
    pub footer: String,
    /// LAN replication. Off by default: a clinic works with zero peers.
    #[serde(default)]
    pub sync: crate::sync::SyncConfig,
}

impl Settings {
    pub fn theme(&self) -> ui_kit::theme::Theme {
        self.theme
            .as_deref()
            .map(ui_kit::theme::Theme::parse)
            .unwrap_or_default()
    }

    /// Display zoom from the status bar. Absent or out-of-range values
    /// (hand-edited file) fall back to the desktop default.
    pub fn zoom(&self) -> f32 {
        self.zoom
            .filter(|z| z.is_finite() && (0.80..=1.15).contains(z))
            .unwrap_or(crate::theme::DESKTOP_ZOOM)
    }

    pub fn currency(&self) -> Currency {
        self.currency
            .as_deref()
            .and_then(money::tender_from_code)
            .unwrap_or_else(|| money::tender_from_code("UGX").expect("UGX is ISO 4217"))
    }

    pub fn clinic_name(&self) -> &str {
        self.clinic_name.as_deref().unwrap_or("Zedko Clinic")
    }

    pub fn address(&self) -> &str {
        self.address.trim()
    }

    pub fn phone(&self) -> &str {
        self.phone.trim()
    }

    pub fn tax_number(&self) -> &str {
        self.tax_number.trim()
    }

    pub fn footer(&self) -> &str {
        self.footer.trim()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_settings_file_written_before_letterhead_still_opens() {
        let path = std::env::temp_dir().join(format!(
            "clinic-letterhead-test-{}.json",
            std::process::id()
        ));
        std::fs::write(&path, r#"{"clinic_name":"Nakawa Clinic","theme":"light"}"#)
            .expect("old settings");
        let settings: Settings = config::load_or_default(&path).expect("load");
        let _ = std::fs::remove_file(&path);
        assert_eq!(settings.clinic_name(), "Nakawa Clinic");
        assert_eq!(settings.address(), "");
        assert_eq!(settings.phone(), "");
        assert_eq!(settings.tax_number(), "");
        assert_eq!(settings.footer(), "");
    }
}
