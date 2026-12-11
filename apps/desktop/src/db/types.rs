#[derive(Clone, Debug)]
pub struct Patient {
    pub id: String,
    pub full_name: String,
    pub phone: String,
    pub age: Option<i64>,
    pub sex: String,
    pub allergies: String,
}

#[derive(Clone, Debug)]
pub struct Visit {
    pub id: String,
    pub patient_id: String,
    pub patient_name: String,
    pub queue_no: i64,
    pub opened_at: i64,
    pub reason: String,
    pub status: String,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub id: String,
    pub visit_id: String,
    pub kind: String,
    pub name: String,
    pub price_minor: i64,
    pub collect_before: bool,
    pub dose: String,
    pub instructions: String,
    pub prescriber: String,
    pub source: String,
    pub waived_by: Option<String>,
    pub on_account: bool,
    pub paid_minor: i64,
    pub delivered_at: Option<i64>,
}

impl Line {
    /// A word first; colour only reinforces it in the UI.
    pub fn status(&self) -> &'static str {
        if self.waived_by.is_some() {
            "Waived"
        } else if self.price_minor == 0 {
            "No charge"
        } else if self.paid_minor >= self.price_minor {
            "Paid ✓"
        } else if self.paid_minor > 0 {
            "Part paid"
        } else if self.on_account {
            "On account"
        } else {
            "To pay"
        }
    }

    pub fn remaining_minor(&self) -> i64 {
        if self.waived_by.is_some() {
            0
        } else {
            (self.price_minor - self.paid_minor).max(0)
        }
    }

    pub fn needs_payment(&self) -> bool {
        matches!(self.status(), "To pay" | "Part paid")
    }
}

#[derive(Clone, Debug)]
pub struct Service {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub price_minor: i64,
    pub cost_minor: i64,
    pub collect_before: bool,
    pub requires_prescription: bool,
}

#[derive(Clone, Debug)]
pub struct Note {
    pub section: String,
    pub body: String,
    pub author: String,
    pub signed: bool,
}
