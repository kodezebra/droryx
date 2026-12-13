use money::Currency;
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Option<String>,
    pub clinic_name: Option<String>,
    pub currency: Option<String>,
    pub zoom: Option<f32>,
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
}
