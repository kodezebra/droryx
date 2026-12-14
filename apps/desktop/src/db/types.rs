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
    pub service_id: Option<String>,
    pub quantity_prescribed: i64,
    pub quantity_given: i64,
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

    /// Tablets still to give. Zero for non-drugs and for legacy drug lines
    /// ordered before quantities were snapshotted onto the line.
    pub fn quantity_left(&self) -> i64 {
        (self.quantity_prescribed - self.quantity_given).max(0)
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
    /// `None` means stock is not tracked yet; seeded drugs keep working.
    pub stock_on_hand: Option<i64>,
    /// ISO `YYYY-MM-DD`, or `None` when no expiry is recorded.
    pub expiry_date: Option<String>,
}

impl Service {
    /// Stock as a word for the Pharmacy screen. `None` for non-drugs and for
    /// tracked, healthy stock (the number itself is shown beside it).
    pub fn stock_word(&self, today_iso: &str) -> Option<String> {
        if self.kind != "drug" {
            return None;
        }
        if let Some(expiry) = &self.expiry_date {
            if expiry.as_str() < today_iso {
                return Some("Expired · do not give".to_owned());
            }
        }
        match self.stock_on_hand {
            None => None,
            Some(0) => Some("Out of stock".to_owned()),
            Some(n) if n <= 5 => Some(format!("Low stock · {n} left")),
            Some(_) => None,
        }
    }

    pub fn is_expired(&self, today_iso: &str) -> bool {
        self.expiry_date
            .as_deref()
            .is_some_and(|expiry| expiry < today_iso)
    }
}

/// One staff account. `role` is the primary hat (mirrored in `staff.role`);
/// `hats` lists every hat the person holds, primary first. `credential` is an
/// Argon2id PHC string, or `None` until the owner gives this person a PIN.
#[derive(Clone, Debug)]
pub struct User {
    pub id: String,
    pub name: String,
    pub role: crate::state::Role,
    pub hats: Vec<crate::state::Role>,
    pub credential: Option<String>,
    pub kind: crate::auth::CredentialKind,
    pub active: bool,
}

#[derive(Clone, Debug)]
pub struct Note {
    pub section: String,
    pub body: String,
    pub author: String,
    pub signed: bool,
}
