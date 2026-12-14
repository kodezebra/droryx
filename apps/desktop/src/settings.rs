use money::Currency;
use serde::{Deserialize, Serialize};

pub const DEFAULT_TEMP_HIGH: f64 = 38.0;
pub const DEFAULT_SYSTOLIC_HIGH: f64 = 140.0;
pub const DEFAULT_DIASTOLIC_HIGH: f64 = 90.0;

fn parse_value(text: &str) -> Option<f64> {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

fn bounded(value: f64, default: f64, min: f64, max: f64) -> f64 {
    if value.is_finite() && (min..=max).contains(&value) {
        value
    } else {
        default
    }
}

/// The High thresholds a clinic uses for vital signs. Stored per PC in
/// settings.json; a hand-edited file with a bad value falls back to the
/// clinical default instead of hiding every warning.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VitalThresholds {
    pub temperature_high_c: f64,
    pub systolic_high: f64,
    pub diastolic_high: f64,
}

impl Default for VitalThresholds {
    fn default() -> Self {
        Self {
            temperature_high_c: DEFAULT_TEMP_HIGH,
            systolic_high: DEFAULT_SYSTOLIC_HIGH,
            diastolic_high: DEFAULT_DIASTOLIC_HIGH,
        }
    }
}

impl VitalThresholds {
    pub fn sanitized(self) -> Self {
        Self {
            temperature_high_c: bounded(self.temperature_high_c, DEFAULT_TEMP_HIGH, 30.0, 45.0),
            systolic_high: bounded(self.systolic_high, DEFAULT_SYSTOLIC_HIGH, 60.0, 300.0),
            diastolic_high: bounded(self.diastolic_high, DEFAULT_DIASTOLIC_HIGH, 30.0, 200.0),
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct VitalWarnings {
    pub temperature: bool,
    pub systolic: bool,
    pub diastolic: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Option<String>,
    pub clinic_name: Option<String>,
    pub currency: Option<String>,
    pub zoom: Option<f32>,
    #[serde(default)]
    pub vitals: VitalThresholds,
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
        self.clinic_name.as_deref().unwrap_or("DrOryx Clinic")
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

    pub fn vitals(&self) -> VitalThresholds {
        self.vitals.sanitized()
    }

    /// Pure so the warning boundary can be tested without a UI. Non-numeric
    /// input simply produces no warning, as it did when the values were fixed.
    pub fn vital_warnings(&self, temp: &str, sys: &str, dia: &str) -> VitalWarnings {
        let limits = self.vitals();
        VitalWarnings {
            temperature: parse_value(temp).is_some_and(|v| v > limits.temperature_high_c),
            systolic: parse_value(sys).is_some_and(|v| v > limits.systolic_high),
            diastolic: parse_value(dia).is_some_and(|v| v > limits.diastolic_high),
        }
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
        assert_eq!(settings.vitals().systolic_high, DEFAULT_SYSTOLIC_HIGH);
    }

    #[test]
    fn bad_thresholds_fall_back_to_defaults() {
        let mut settings = Settings {
            vitals: VitalThresholds {
                temperature_high_c: f64::NAN,
                systolic_high: 9000.0,
                diastolic_high: -1.0,
            },
            ..Default::default()
        };
        assert_eq!(settings.vitals(), VitalThresholds::default());
        settings.vitals.systolic_high = 150.0;
        assert_eq!(settings.vitals().systolic_high, 150.0);
    }

    #[test]
    fn configured_thresholds_move_the_warning_boundary() {
        let mut settings = Settings::default();
        settings.vitals.systolic_high = 150.0;
        let warnings = settings.vital_warnings("37.2", "145", "80");
        assert!(!warnings.systolic, "145 is under the configured 150");
        assert!(settings.vital_warnings("37.2", "151", "80").systolic);
        assert!(settings.vital_warnings("39", "120", "80").temperature);
        assert!(!settings.vital_warnings("", "n/a", "80").systolic);
    }
}
