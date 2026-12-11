use money::Currency;
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Option<String>,
    pub clinic_name: Option<String>,
    pub currency: Option<String>,
}

impl Settings {
    pub fn theme(&self) -> ui_kit::theme::Theme {
        self.theme
            .as_deref()
            .map(ui_kit::theme::Theme::parse)
            .unwrap_or_default()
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
