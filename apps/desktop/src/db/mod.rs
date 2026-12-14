pub mod fhir;
pub mod schema;
pub mod staff;
pub mod sync;
pub mod terminology;
pub mod types;

pub use schema::{APPLICATION_ID, MIGRATIONS};
pub use sync::{
    SyncPeer, add_or_update_peer, apply_rows, pull_page, save_sync_cursor, sync_peers,
    update_peer_endpoint,
};
pub use types::{Line, Note, Patient, Service, User, Visit};

use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn day_label(secs: i64) -> String {
    // Civil date from days since epoch (Howard Hinnant's algorithm).
    let days = secs.div_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{:02} {:02} {}", d, m, year)
}

pub fn patients(conn: &Connection, query: &str) -> Result<Vec<Patient>> {
    let like = format!("%{}%", query.trim());
    let mut stmt = conn.prepare(
        "SELECT id, full_name, COALESCE(phone,''), age, COALESCE(sex,''), COALESCE(allergies,'')
           FROM patients
          WHERE archived = 0 AND (?1 = '' OR full_name LIKE ?2 OR COALESCE(phone,'') LIKE ?2)
          ORDER BY full_name LIMIT 300",
    )?;
    let rows = stmt.query_map(params![query.trim(), like], |r| {
        Ok(Patient {
            id: r.get(0)?,
            full_name: r.get(1)?,
            phone: r.get(2)?,
            age: r.get(3)?,
            sex: r.get(4)?,
            allergies: r.get(5)?,
        })
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(Into::into)
}

pub fn create_patient(
    conn: &Connection,
    name: &str,
    phone: &str,
    age: Option<i64>,
    sex: &str,
    allergies: &str,
) -> Result<Patient> {
    let patient = Patient {
        id: new_id(),
        full_name: name.trim().to_owned(),
        phone: phone.trim().to_owned(),
        age,
        sex: sex.trim().to_owned(),
        allergies: allergies.trim().to_owned(),
    };
    conn.execute(
        "INSERT INTO patients (id, full_name, phone, age, sex, allergies) VALUES (?1,?2,?3,?4,?5,?6)",
        params![
            patient.id,
            patient.full_name,
            patient.phone,
            patient.age,
            patient.sex,
            patient.allergies
        ],
    )?;
    Ok(patient)
}

pub fn next_queue_no(conn: &Connection) -> Result<i64> {
    let max: i64 = conn.query_row(
        "SELECT COALESCE(MAX(queue_no), 0) FROM visits WHERE opened_at >= ?1",
        params![now() - 86_400],
        |r| r.get(0),
    )?;
    Ok(max + 1)
}

pub fn create_visit(
    conn: &Connection,
    patient_id: &str,
    reason: &str,
    opened_by: &str,
) -> Result<Visit> {
    let visit = Visit {
        id: new_id(),
        patient_id: patient_id.to_owned(),
        patient_name: String::new(),
        queue_no: next_queue_no(conn)?,
        opened_at: now(),
        reason: reason.to_owned(),
        status: "waiting".to_owned(),
    };
    conn.execute(
        "INSERT INTO visits (id, patient_id, queue_no, opened_at, opened_by, reason, status)
         VALUES (?1,?2,?3,?4,?5,?6,'waiting')",
        params![
            visit.id,
            visit.patient_id,
            visit.queue_no,
            visit.opened_at,
            opened_by,
            visit.reason
        ],
    )?;
    Ok(visit_by_id(conn, &visit.id)?.expect("the visit was just inserted"))
}

pub fn visit_by_id(conn: &Connection, id: &str) -> Result<Option<Visit>> {
    conn.query_row(
        "SELECT v.id, v.patient_id, p.full_name, v.queue_no, v.opened_at, v.reason, v.status
           FROM visits v JOIN patients p ON p.id = v.patient_id
          WHERE v.id = ?1 AND v.deleted_at IS NULL",
        params![id],
        |r| {
            Ok(Visit {
                id: r.get(0)?,
                patient_id: r.get(1)?,
                patient_name: r.get(2)?,
                queue_no: r.get(3)?,
                opened_at: r.get(4)?,
                reason: r.get(5)?,
                status: r.get(6)?,
            })
        },
    )
    .optional()
    .map_err(Into::into)
}

pub fn visits(conn: &Connection, since: i64, limit: i64) -> Result<Vec<Visit>> {
    let mut stmt = conn.prepare(
        "SELECT v.id, v.patient_id, p.full_name, v.queue_no, v.opened_at, v.reason, v.status
           FROM visits v JOIN patients p ON p.id = v.patient_id
          WHERE v.deleted_at IS NULL AND v.opened_at >= ?1
          ORDER BY v.queue_no DESC LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![since, limit], |r| {
        Ok(Visit {
            id: r.get(0)?,
            patient_id: r.get(1)?,
            patient_name: r.get(2)?,
            queue_no: r.get(3)?,
            opened_at: r.get(4)?,
            reason: r.get(5)?,
            status: r.get(6)?,
        })
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(Into::into)
}

/// Every visit still open, regardless of age. The 7-day window is for Today;
/// a test ordered last week is still work the Lab must see.
pub fn open_visit_ids(conn: &Connection) -> Result<Vec<(String, String)>> {
    let mut stmt = conn.prepare(
        "SELECT v.id, COALESCE(p.full_name, '')
           FROM visits v LEFT JOIN patients p ON p.id = v.patient_id
          WHERE v.deleted_at IS NULL AND v.status != 'done'
          ORDER BY v.queue_no",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(Into::into)
}

pub fn services(conn: &Connection) -> Result<Vec<Service>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, kind, price_minor, cost_minor, collect_before, requires_prescription,
                stock_on_hand, expiry_date
           FROM services WHERE archived = 0 ORDER BY kind, name",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Service {
            id: r.get(0)?,
            name: r.get(1)?,
            kind: r.get(2)?,
            price_minor: r.get(3)?,
            cost_minor: r.get(4)?,
            collect_before: r.get::<_, i64>(5)? != 0,
            requires_prescription: r.get::<_, i64>(6)? != 0,
            stock_on_hand: r.get(7)?,
            expiry_date: r.get(8)?,
        })
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(Into::into)
}

/// Services are edited in place; old visit lines keep their own snapshots,
/// so changing a price or cost here never rewrites history.
pub fn save_service(conn: &Connection, service: &Service) -> Result<()> {
    conn.execute(
        "INSERT INTO services
           (id, name, kind, price_minor, cost_minor, collect_before, requires_prescription,
            stock_on_hand, expiry_date)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)
         ON CONFLICT(id) DO UPDATE SET
           name = excluded.name,
           kind = excluded.kind,
           price_minor = excluded.price_minor,
           cost_minor = excluded.cost_minor,
           collect_before = excluded.collect_before,
           requires_prescription = excluded.requires_prescription,
           stock_on_hand = excluded.stock_on_hand,
           expiry_date = excluded.expiry_date",
        params![
            service.id,
            service.name.trim(),
            service.kind,
            service.price_minor,
            service.cost_minor,
            service.collect_before,
            service.requires_prescription,
            service.stock_on_hand,
            service.expiry_date
        ],
    )?;
    Ok(())
}

pub fn archive_service(conn: &Connection, id: &str) -> Result<()> {
    conn.execute(
        "UPDATE services SET archived = 1 WHERE id = ?1",
        params![id],
    )?;
    Ok(())
}

pub fn service_by_id(conn: &Connection, id: &str) -> Result<Option<Service>> {
    conn.query_row(
        "SELECT id, name, kind, price_minor, cost_minor, collect_before, requires_prescription,
                stock_on_hand, expiry_date
           FROM services WHERE id = ?1 AND archived = 0",
        params![id],
        |r| {
            Ok(Service {
                id: r.get(0)?,
                name: r.get(1)?,
                kind: r.get(2)?,
                price_minor: r.get(3)?,
                cost_minor: r.get(4)?,
                collect_before: r.get::<_, i64>(5)? != 0,
                requires_prescription: r.get::<_, i64>(6)? != 0,
                stock_on_hand: r.get(7)?,
                expiry_date: r.get(8)?,
            })
        },
    )
    .optional()
    .map_err(Into::into)
}

/// Gross margin from delivered lines, using the cost snapshotted at order time.
pub fn margin_since(conn: &Connection, since: i64) -> Result<i64> {
    conn.query_row(
        "SELECT COALESCE(SUM(l.price_minor - l.cost_minor), 0)
           FROM visit_lines l
          WHERE l.delivered_at >= ?1 AND l.deleted_at IS NULL",
        params![since],
        |r| r.get(0),
    )
    .map_err(Into::into)
}

pub fn lines(conn: &Connection, visit_id: &str) -> Result<Vec<Line>> {
    let mut stmt = conn.prepare(
        "SELECT l.id, l.visit_id, l.kind, l.name, l.price_minor, l.collect_before,
                COALESCE(l.dose,''), COALESCE(l.instructions,''), l.service_id,
                l.quantity_prescribed, l.quantity_given,
                COALESCE(l.prescriber,''), COALESCE(l.source,''), l.waived_by, l.delivered_at,
                COALESCE((SELECT SUM(pl.amount_minor) FROM payment_lines pl
                           JOIN payments p ON p.id = pl.payment_id
                          WHERE pl.visit_line_id = l.id), 0),
                EXISTS(SELECT 1 FROM payment_lines pl
                         JOIN payments p ON p.id = pl.payment_id
                        WHERE pl.visit_line_id = l.id AND p.method = 'on_account')
           FROM visit_lines l
          WHERE l.visit_id = ?1 AND l.deleted_at IS NULL
          ORDER BY l.rowid",
    )?;
    let rows = stmt.query_map(params![visit_id], |r| {
        Ok(Line {
            id: r.get(0)?,
            visit_id: r.get(1)?,
            kind: r.get(2)?,
            name: r.get(3)?,
            price_minor: r.get(4)?,
            collect_before: r.get::<_, i64>(5)? != 0,
            dose: r.get(6)?,
            instructions: r.get(7)?,
            prescriber: r.get(11)?,
            source: r.get(12)?,
            waived_by: r.get(13)?,
            delivered_at: r.get(14)?,
            paid_minor: r.get(15)?,
            on_account: r.get::<_, i64>(16)? != 0,
            service_id: r.get(8)?,
            quantity_prescribed: r.get(9)?,
            quantity_given: r.get(10)?,
        })
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(Into::into)
}

#[cfg(test)]
pub fn add_line(
    conn: &Connection,
    visit_id: &str,
    service: &Service,
    prescriber: &str,
    source: &str,
) -> Result<String> {
    add_line_full(conn, visit_id, service, prescriber, source, "", "", 0)
}

/// `add_line` with the order snapshot carried onto the row: the catalog id,
/// the dose/instructions the doctor typed, and how much was prescribed. The
/// snapshot is what the Pharmacy screen reads later, so catalog edits made
/// afterwards never change what was ordered.
#[allow(clippy::too_many_arguments)]
pub fn add_line_full(
    conn: &Connection,
    visit_id: &str,
    service: &Service,
    prescriber: &str,
    source: &str,
    dose: &str,
    instructions: &str,
    quantity_prescribed: i64,
) -> Result<String> {
    let id = new_id();
    conn.execute(
        "INSERT INTO visit_lines
           (id, visit_id, kind, name, price_minor, cost_minor, collect_before, prescriber,
            source, dose, instructions, service_id, quantity_prescribed)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
        params![
            id,
            visit_id,
            service.kind,
            service.name,
            service.price_minor,
            service.cost_minor,
            service.collect_before,
            prescriber,
            source,
            dose,
            instructions,
            service.id,
            quantity_prescribed.max(0)
        ],
    )?;
    Ok(id)
}

/// Append a diagnosis to `visit_diagnoses` and return its new `id`.
pub fn record_visit_diagnosis(
    conn: &Connection,
    visit_id: &str,
    icd10_code: &str,
    icd10_title: &str,
    clinician_term: &str,
    recorded_by: &str,
) -> Result<String> {
    let id = new_id();
    conn.execute(
        "INSERT INTO visit_diagnoses
           (id, visit_id, icd10_code, icd10_title_snapshot, clinician_term_snapshot,
            is_primary, recorded_at, recorded_by)
         VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6, ?7)",
        params![
            id,
            visit_id,
            icd10_code,
            icd10_title,
            clinician_term,
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs()
                .to_string(),
            recorded_by,
        ],
    )?;
    Ok(id)
}

/// Silently attach `diagnosis_id` and `icd10_code_snapshot` to an existing `visit_lines` row.
pub fn link_line_diagnosis(
    conn: &Connection,
    line_id: &str,
    diagnosis_id: &str,
    icd10_code: &str,
) -> Result<()> {
    conn.execute(
        "UPDATE visit_lines SET diagnosis_id = ?1, icd10_code_snapshot = ?2 WHERE id = ?3",
        params![diagnosis_id, icd10_code, line_id],
    )?;
    Ok(())
}

/// Give `quantity` of a drug line: append the dispense, top up the line, drop
/// tracked stock by the same amount, and mark the medication request given.
/// One transaction, so the counts can never disagree. Returns the quantity
/// still left to give after this give.
pub fn record_drug_given(
    conn: &Connection,
    line_id: &str,
    quantity: i64,
    by: &str,
    by_id: &str,
    by_hat: &str,
) -> Result<i64> {
    if quantity <= 0 {
        return Err(anyhow::anyhow!("quantity must be positive"));
    }
    tx(conn, |conn| {
        let (visit_id, service_id): (String, Option<String>) = conn
            .query_row(
                "SELECT visit_id, service_id FROM visit_lines WHERE id = ?1 AND deleted_at IS NULL",
                params![line_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| anyhow::anyhow!("line not found"))?;
        let given = quantity;
        conn.execute(
            "INSERT INTO dispenses (id, line_id, service_id, quantity, given_by, given_at, given_by_id, given_by_hat)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![new_id(), line_id, service_id, given, by, now(), by_id, by_hat],
        )?;
        conn.execute(
            "UPDATE visit_lines SET quantity_given = quantity_given + ?2, delivered_by = ?3
              WHERE id = ?1",
            params![line_id, given, by],
        )?;
        if let Some(service_id) = service_id.as_deref() {
            conn.execute(
                "UPDATE services SET stock_on_hand = MAX(stock_on_hand - ?2, 0)
                  WHERE id = ?1 AND stock_on_hand IS NOT NULL",
                params![service_id, given],
            )?;
        }
        conn.execute(
            "UPDATE medication_requests SET dispense_status = 'dispensed'
              WHERE line_id = ?1 AND deleted_at IS NULL",
            params![line_id],
        )?;
        let left: i64 = conn.query_row(
            "SELECT MAX(quantity_prescribed - quantity_given, 0) FROM visit_lines WHERE id = ?1",
            params![line_id],
            |r| r.get(0),
        )?;
        let _ = visit_id;
        Ok(left)
    })
}

/// ISO date (`YYYY-MM-DD`) for "today". Lexicographic order matches date
/// order, which is all expiry comparisons need.
pub fn today_iso() -> String {
    let days = now().div_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (365 * yoe + yoe / 4 - yoe / 100);
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{year:04}-{m:02}-{d:02}")
}

/// Append a legacy order row. Service requests point at this row, and the lab
/// writes one `results` row per order, so the printer and the old screens keep
/// working without a second source of truth.
pub fn add_order(conn: &Connection, visit_id: &str, name: &str, by: &str) -> Result<String> {
    let id = new_id();
    conn.execute(
        "INSERT INTO orders (id, visit_id, name, status, ordered_by, created_at)
         VALUES (?1,?2,?3,'ordered',?4,?5)",
        params![id, visit_id, name, by, now()],
    )?;
    Ok(id)
}

#[derive(Clone, Debug)]
pub struct ConsultDraft {
    pub id: String,
    pub encounter_id: String,
    pub payload_json: String,
}

/// Persist an uncommitted consultation. The payload is a private, escaped
/// line format owned by the state layer; nothing else reads it.
pub fn save_consult_draft(
    conn: &Connection,
    encounter_id: &str,
    payload: &str,
    by: &str,
) -> Result<String> {
    let id = new_id();
    conn.execute(
        "INSERT INTO consult_drafts (id, encounter_id, payload_json, saved_at, saved_by)
         VALUES (?1,?2,?3,?4,?5)",
        params![id, encounter_id, payload, now(), by],
    )?;
    Ok(id)
}

pub fn latest_consult_draft(conn: &Connection, encounter_id: &str) -> Result<Option<ConsultDraft>> {
    conn.query_row(
        "SELECT id, encounter_id, payload_json
           FROM consult_drafts
          WHERE encounter_id = ?1 AND consumed_at IS NULL AND deleted_at IS NULL
          ORDER BY rowid DESC LIMIT 1",
        params![encounter_id],
        |r| {
            Ok(ConsultDraft {
                id: r.get(0)?,
                encounter_id: r.get(1)?,
                payload_json: r.get(2)?,
            })
        },
    )
    .optional()
    .map_err(Into::into)
}

pub fn consume_consult_draft(conn: &Connection, id: &str) -> Result<()> {
    conn.execute(
        "UPDATE consult_drafts SET consumed_at = ?2 WHERE id = ?1 AND consumed_at IS NULL",
        params![id, now()],
    )?;
    Ok(())
}

pub fn mark_delivered(conn: &Connection, line_id: &str, by: &str) -> Result<()> {
    conn.execute(
        "UPDATE visit_lines SET delivered_at = ?2, delivered_by = ?3 WHERE id = ?1 AND delivered_at IS NULL",
        params![line_id, now(), by],
    )?;
    Ok(())
}

pub fn waive_line(
    conn: &Connection,
    line_id: &str,
    by: &str,
    by_id: &str,
    by_hat: &str,
    reason: &str,
) -> Result<()> {
    conn.execute(
        "UPDATE visit_lines SET waived_by = ?2, waived_reason = ?3, waived_by_id = ?4, waived_by_hat = ?5 WHERE id = ?1",
        params![line_id, by, reason, by_id, by_hat],
    )?;
    Ok(())
}

/// `storage::Store` exposes only a shared connection, so product transactions
/// use explicit BEGIN/COMMIT rather than `Connection::transaction` (which needs
/// `&mut`). Rollback on any error; nothing is half-written.
pub(crate) fn tx<T>(conn: &Connection, work: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
    conn.execute_batch("BEGIN IMMEDIATE;")?;
    match work(conn) {
        Ok(value) => {
            conn.execute_batch("COMMIT;")?;
            Ok(value)
        }
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK;");
            Err(e)
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn add_payment(
    conn: &Connection,
    visit_id: &str,
    line_ids: &[String],
    method: &str,
    received_by: &str,
    received_by_id: &str,
    received_by_hat: &str,
    tendered_minor: i64,
) -> Result<()> {
    if line_ids.is_empty() || tendered_minor <= 0 {
        return Ok(());
    }
    tx(conn, |conn| {
        let payment_id = new_id();
        conn.execute(
            "INSERT INTO payments (id, visit_id, method, received_at, received_by, received_by_id, received_by_hat) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![
                payment_id,
                visit_id,
                method,
                now(),
                received_by,
                received_by_id,
                received_by_hat
            ],
        )?;
        let mut left = tendered_minor;
        for line_id in line_ids {
            if left <= 0 {
                break;
            }
            let price: i64 = conn.query_row(
                "SELECT price_minor FROM visit_lines WHERE id = ?1",
                params![line_id],
                |r| r.get(0),
            )?;
            let paid: i64 = conn.query_row(
                "SELECT COALESCE(SUM(amount_minor),0) FROM payment_lines WHERE visit_line_id = ?1",
                params![line_id],
                |r| r.get(0),
            )?;
            let room = (price - paid).max(0).min(left);
            if room > 0 {
                conn.execute(
                    "INSERT INTO payment_lines (id, payment_id, visit_line_id, amount_minor) VALUES (?1,?2,?3,?4)",
                    params![new_id(), payment_id, line_id, room],
                )?;
                left -= room;
            }
        }
        Ok(())
    })
}

/// "Treat now, pay later" marks the lines as on account without taking money.
/// A zero-amount payment row is enough for the derived status to read On account.
pub fn mark_on_account(
    conn: &Connection,
    visit_id: &str,
    line_ids: &[String],
    by: &str,
    by_id: &str,
    by_hat: &str,
) -> Result<()> {
    if line_ids.is_empty() {
        return Ok(());
    }
    tx(conn, |conn| {
        let id = new_id();
        conn.execute(
            "INSERT INTO payments (id, visit_id, method, received_at, received_by, note, received_by_id, received_by_hat)
             VALUES (?1,?2,'on_account',?3,?4,'treat now, pay later',?5,?6)",
            params![id, visit_id, now(), by, by_id, by_hat],
        )?;
        for line_id in line_ids {
            conn.execute(
                "INSERT INTO payment_lines (id, payment_id, visit_line_id, amount_minor) VALUES (?1,?2,?3,0)",
                params![new_id(), id, line_id],
            )?;
        }
        Ok(())
    })
}

pub fn reverse_last_payment(conn: &Connection, visit_id: &str) -> Result<bool> {
    let last: Option<(String, Vec<(String, i64)>)> = conn
        .query_row(
            "SELECT id, method FROM payments
              WHERE visit_id = ?1 AND method != 'reversal'
              ORDER BY rowid DESC LIMIT 1",
            params![visit_id],
            |r| r.get::<_, String>(0).map(|id| (id, ())),
        )
        .optional()?
        .map(|(id, _)| (id, Vec::new()));
    let Some((payment_id, _)) = last else {
        return Ok(false);
    };
    let mut stmt = conn
        .prepare("SELECT visit_line_id, amount_minor FROM payment_lines WHERE payment_id = ?1")?;
    let parts = stmt
        .query_map(params![payment_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    tx(conn, |conn| {
        let reversal_id = new_id();
        conn.execute(
            "INSERT INTO payments (id, visit_id, method, received_at, note) VALUES (?1,?2,'reversal',?3,?4)",
            params![reversal_id, visit_id, now(), format!("reverses {payment_id}")],
        )?;
        for (line_id, amount) in parts {
            conn.execute(
                "INSERT INTO payment_lines (id, payment_id, visit_line_id, amount_minor) VALUES (?1,?2,?3,?4)",
                params![new_id(), reversal_id, line_id, -amount],
            )?;
        }
        Ok(true)
    })
}

#[allow(clippy::too_many_arguments)]
pub fn add_note(
    conn: &Connection,
    visit_id: &str,
    author: &str,
    author_id: &str,
    author_hat: &str,
    section: &str,
    body: &str,
    signed: bool,
) -> Result<()> {
    conn.execute(
        "INSERT INTO encounter_notes (id, visit_id, author, section, body, created_at, signed, author_id, author_hat)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        params![
            new_id(),
            visit_id,
            author,
            section,
            body.trim(),
            now(),
            signed,
            author_id,
            author_hat
        ],
    )?;
    Ok(())
}

pub fn notes(conn: &Connection, visit_id: &str) -> Result<Vec<Note>> {
    let mut stmt = conn.prepare(
        "SELECT section, body, author, signed FROM encounter_notes
          WHERE visit_id = ?1 AND deleted_at IS NULL ORDER BY rowid",
    )?;
    let rows = stmt.query_map(params![visit_id], |r| {
        Ok(Note {
            section: r.get(0)?,
            body: r.get(1)?,
            author: r.get(2)?,
            signed: r.get::<_, i64>(3)? != 0,
        })
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(Into::into)
}

pub fn add_vitals(
    conn: &Connection,
    visit_id: &str,
    bp: &str,
    pulse: &str,
    temperature: &str,
    by: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO vitals (id, visit_id, bp, pulse, temperature, recorded_at, recorded_by)
         VALUES (?1,?2,?3,?4,?5,?6,?7)",
        params![new_id(), visit_id, bp, pulse, temperature, now(), by],
    )?;
    Ok(())
}

pub fn collected_since(conn: &Connection, since: i64) -> Result<i64> {
    conn.query_row(
        "SELECT COALESCE(SUM(pl.amount_minor), 0)
           FROM payment_lines pl JOIN payments p ON p.id = pl.payment_id
          WHERE p.received_at >= ?1",
        params![since],
        |r| r.get(0),
    )
    .map_err(Into::into)
}

pub fn patient_by_id(conn: &Connection, id: &str) -> Result<Option<Patient>> {
    conn.query_row(
        "SELECT id, full_name, COALESCE(phone,''), age, COALESCE(sex,''), COALESCE(allergies,'')
           FROM patients WHERE id = ?1 AND archived = 0",
        params![id],
        |r| {
            Ok(Patient {
                id: r.get(0)?,
                full_name: r.get(1)?,
                phone: r.get(2)?,
                age: r.get(3)?,
                sex: r.get(4)?,
                allergies: r.get(5)?,
            })
        },
    )
    .optional()
    .map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;
    use storage::Store;

    fn store() -> Store {
        let mut store = Store::open_in_memory().expect("in-memory store");
        store.migrate(MIGRATIONS).expect("migrations");
        store
    }

    fn patient_and_visit(store: &Store, reason: &str) -> String {
        let conn = store.conn();
        let patient = create_patient(conn, "Anna N.", "0712000000", Some(34), "F", "penicillin")
            .expect("patient");
        create_visit(conn, &patient.id, reason, "Mary")
            .expect("visit")
            .id
    }

    fn service(store: &Store, id: &str) -> Service {
        services(store.conn())
            .expect("services")
            .into_iter()
            .find(|s| s.id == id)
            .expect("seeded service")
    }

    #[test]
    fn line_status_is_derived_from_payments() {
        let store = store();
        let visit_id = patient_and_visit(&store, "test");
        let conn = store.conn();
        let lab = service(&store, "svc-malaria");
        add_line(conn, &visit_id, &lab, "", "").expect("line");

        let line = lines(conn, &visit_id).expect("lines").remove(0);
        assert_eq!(line.status(), "To pay");

        add_payment(
            conn,
            &visit_id,
            std::slice::from_ref(&line.id),
            "cash",
            "Mary",
            "staff-test",
            "front",
            1_000,
        )
        .expect("part payment");
        assert_eq!(
            lines(conn, &visit_id).expect("lines")[0].status(),
            "Part paid"
        );

        add_payment(
            conn,
            &visit_id,
            std::slice::from_ref(&line.id),
            "cash",
            "Mary",
            "staff-test",
            "front",
            1_000,
        )
        .expect("rest");
        assert_eq!(lines(conn, &visit_id).expect("lines")[0].status(), "Paid ✓");

        assert!(reverse_last_payment(conn, &visit_id).expect("reversal"));
        assert_eq!(
            lines(conn, &visit_id).expect("lines")[0].status(),
            "Part paid"
        );
    }

    #[test]
    fn free_consultation_is_no_charge_and_keeps_its_price() {
        let store = store();
        let visit_id = patient_and_visit(&store, "doctor");
        let conn = store.conn();
        let consult = service(&store, "svc-consult");
        add_line(conn, &visit_id, &consult, "Dr A", "this_visit").expect("line");
        assert_eq!(
            lines(conn, &visit_id).expect("lines")[0].status(),
            "No charge"
        );

        conn.execute(
            "UPDATE services SET price_minor = 5000 WHERE id = 'svc-consult'",
            [],
        )
        .expect("price change");
        let line = lines(conn, &visit_id).expect("lines").remove(0);
        assert_eq!(line.price_minor, 0, "an old visit keeps its snapshot");
        assert_eq!(line.status(), "No charge");
    }

    #[test]
    fn items_can_be_paid_in_any_order() {
        let store = store();
        let visit_id = patient_and_visit(&store, "test");
        let conn = store.conn();
        let lab = service(&store, "svc-malaria");
        let drug = service(&store, "svc-artemether");
        add_line(conn, &visit_id, &lab, "", "").expect("lab line");
        add_line(conn, &visit_id, &drug, "Dr A", "this_visit").expect("drug line");
        let ids: Vec<String> = lines(conn, &visit_id)
            .expect("lines")
            .into_iter()
            .map(|l| l.id)
            .collect();

        add_payment(
            conn,
            &visit_id,
            &[ids[1].clone()],
            "cash",
            "Mary",
            "staff-test",
            "front",
            3_500,
        )
        .expect("drug first");
        let got = lines(conn, &visit_id).expect("lines");
        assert_eq!(got[0].status(), "To pay");
        assert_eq!(got[1].status(), "Paid ✓");

        add_payment(
            conn,
            &visit_id,
            &[ids[0].clone()],
            "mobile_money",
            "Mary",
            "staff-test",
            "front",
            2_000,
        )
        .expect("lab later");
        let got = lines(conn, &visit_id).expect("lines");
        assert_eq!(got[0].status(), "Paid ✓");
        assert_eq!(got[1].status(), "Paid ✓");
    }

    #[test]
    fn treat_now_pay_later_reads_on_account() {
        let store = store();
        let visit_id = patient_and_visit(&store, "test");
        let conn = store.conn();
        let lab = service(&store, "svc-malaria");
        add_line(conn, &visit_id, &lab, "", "").expect("line");
        let id = lines(conn, &visit_id).expect("lines")[0].id.clone();
        mark_on_account(conn, &visit_id, &[id], "Mary", "staff-test", "front").expect("on account");
        assert_eq!(
            lines(conn, &visit_id).expect("lines")[0].status(),
            "On account"
        );
    }

    #[test]
    fn migration_5_applies_to_a_populated_v4_database() {
        // Regression: the v5 backfill copied quantity_prescribed from a
        // subquery that is NULL for every line without a medication request
        // (labs, consults, pre-projection rows). On a real database that
        // tripped the new NOT NULL column; empty test databases never saw it.
        let path =
            std::env::temp_dir().join(format!("clinic-mig5-{}-{}.db", std::process::id(), now()));
        let _ = std::fs::remove_file(&path);
        let mut store = Store::open(&path).expect("open");
        store.migrate(&MIGRATIONS[..4]).expect("migrations 1-4");
        let conn = store.conn();
        let patient = create_patient(conn, "Old Visit", "", None, "", "").expect("patient");
        let visit = create_visit(conn, &patient.id, "doctor", "Mary").expect("visit");
        // A lab line (no medication request behind it) and a delivered one.
        conn.execute(
            "INSERT INTO visit_lines (id, visit_id, kind, name, price_minor) \
             VALUES ('line-lab', ?1, 'lab', 'Malaria test', 2000)",
            params![visit.id],
        )
        .expect("lab line");
        conn.execute(
            "INSERT INTO visit_lines (id, visit_id, kind, name, price_minor, delivered_at) \
             VALUES ('line-consult', ?1, 'consultation', 'Consultation', 0, ?2)",
            params![visit.id, now()],
        )
        .expect("consult line");
        let _ = conn;

        store
            .migrate(MIGRATIONS)
            .expect("migration 5 on populated db");

        let conn = store.conn();
        let rows: Vec<(String, i64, i64, Option<String>)> = {
            let mut stmt = conn
                .prepare(
                    "SELECT id, quantity_prescribed, quantity_given, service_id \
                       FROM visit_lines ORDER BY id",
                )
                .expect("prepare");
            let mapped = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                .expect("query");
            mapped.collect::<rusqlite::Result<Vec<_>>>().expect("rows")
        };
        assert_eq!(
            rows,
            vec![
                (
                    "line-consult".to_owned(),
                    0,
                    0,
                    Some("svc-consult".to_owned())
                ),
                ("line-lab".to_owned(), 0, 0, Some("svc-malaria".to_owned())),
            ],
            "backfill leaves 0 where there was nothing to copy, and links services by name"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn service_edits_do_not_change_old_visits_or_margin() {
        let store = store();
        let visit_id = patient_and_visit(&store, "test");
        let conn = store.conn();
        let mut lab = service(&store, "svc-malaria");
        lab.cost_minor = 1_200;
        save_service(conn, &lab).expect("save cost");
        add_line(conn, &visit_id, &lab, "", "").expect("line");
        let line_id = lines(conn, &visit_id).expect("lines")[0].id.clone();
        mark_delivered(conn, &line_id, "Mary").expect("delivered");
        assert_eq!(margin_since(conn, now() - 86_400).expect("margin"), 800);

        let mut changed = lab.clone();
        changed.price_minor = 9_000;
        changed.cost_minor = 7_000;
        save_service(conn, &changed).expect("change catalog price and cost");
        let line = lines(conn, &visit_id).expect("lines").remove(0);
        assert_eq!(line.price_minor, 2_000, "price snapshot is unchanged");
        assert_eq!(margin_since(conn, now() - 86_400).expect("margin"), 800);
        assert_eq!(
            service_by_id(conn, &lab.id)
                .expect("service")
                .expect("present")
                .price_minor,
            9_000
        );
    }
}
