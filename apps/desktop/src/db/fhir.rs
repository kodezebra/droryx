//! FHIR-aligned projections over the existing ledgers.
//!
//! The v1 tables (`visits`, `visit_lines`, `payments`) stay authoritative: they
//! hold the append-only history and the derived payment status. The tables added
//! by migration 3 mirror that data under the resource names used by HL7 FHIR so
//! a future export is a one-to-one struct mapping, not a schema rewrite.
//!
//! Nothing here changes how money is stored. Prices and totals are integer
//! minor units, and no mutable `paid` flag exists on an invoice.

// The projection structs are complete resource shapes for a future FHIR
// export; not every field is read by today's screens.
#![allow(dead_code)]

use super::{new_id, now};
use crate::settings::{DEFAULT_DIASTOLIC_HIGH, DEFAULT_SYSTOLIC_HIGH, DEFAULT_TEMP_HIGH};
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};

/// Station vocabulary used by the live lobby. It maps onto the legacy visit
/// status so both the new board and the old screens read the same truth.
pub const STATIONS: [&str; 6] = [
    "waiting",
    "triage",
    "doctor",
    "lab",
    "pharmacy",
    "completed",
];

pub fn station_to_legacy(station: &str) -> &'static str {
    match station {
        "triage" => "waiting",
        "doctor" => "with_doctor",
        "lab" | "pharmacy" => "at_counter",
        "completed" => "done",
        _ => "waiting",
    }
}

pub fn legacy_to_station(status: &str) -> &'static str {
    match status {
        "with_doctor" | "with doctor" => "doctor",
        "at_counter" | "at counter" => "lab",
        "done" | "void" | "completed" => "completed",
        _ => "waiting",
    }
}

#[derive(Clone, Debug)]
pub struct Encounter {
    pub id: String,
    pub visit_id: String,
    pub patient_id: String,
    pub patient_name: String,
    pub queue_no: i64,
    pub encounter_type: String,
    pub status: String,
    pub priority: String,
    pub chief_complaint: String,
    pub arrived_at: i64,
}

#[derive(Clone, Debug)]
pub struct Observation {
    pub id: String,
    pub code: String,
    pub display_name: String,
    pub category: String,
    pub value_numeric: Option<f64>,
    pub value_text: String,
    pub unit: String,
    pub abnormal_flag: String,
    pub recorded_at: i64,
}

#[derive(Clone, Debug)]
pub struct Condition {
    pub id: String,
    pub icd10_code: String,
    pub description: String,
    pub clinical_status: String,
    pub recorded_at: i64,
}

#[derive(Clone, Debug)]
pub struct ServiceRequest {
    pub id: String,
    pub line_id: Option<String>,
    pub order_id: Option<String>,
    pub catalog_code: String,
    pub test_name: String,
    pub status: String,
    pub price_minor: i64,
    pub ordered_at: i64,
}

#[derive(Clone, Debug)]
pub struct MedicationRequest {
    pub id: String,
    pub line_id: Option<String>,
    pub drug_code: String,
    pub drug_name: String,
    pub dosage: String,
    pub frequency: String,
    pub duration_days: i64,
    pub quantity_prescribed: i64,
    pub instructions: String,
    pub dispense_status: String,
    pub unit_price_minor: i64,
    pub ordered_at: i64,
}

/// Create the projection for a visit if it does not exist yet, and return it.
/// Called from check-in and from `backfill`, so old and new visits converge.
pub fn ensure_encounter(conn: &Connection, visit_id: &str) -> Result<Encounter> {
    if let Some(found) = encounter_by_visit(conn, visit_id)? {
        return Ok(found);
    }
    let visit: (String, String, String, i64, String) = conn.query_row(
        "SELECT patient_id, reason, status, opened_at,
                COALESCE((SELECT full_name FROM patients WHERE id = v.patient_id), '')
           FROM visits v WHERE id = ?1 AND deleted_at IS NULL",
        params![visit_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )?;
    // Derived from the visit, so two PCs that both project the same visit
    // arrive at the same portable id and sync can merge one row, not collide
    // on the UNIQUE(visit_id) constraint.
    let id = format!("enc-{visit_id}");
    conn.execute(
        "INSERT INTO encounters
            (id, visit_id, patient_id, encounter_type, status, arrived_at, updated_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7)",
        params![
            id,
            visit_id,
            visit.0,
            visit.1,
            legacy_to_station(&visit.2),
            visit.3,
            now()
        ],
    )?;
    Ok(encounter_by_visit(conn, visit_id)?.expect("just inserted"))
}

pub fn encounter_by_visit(conn: &Connection, visit_id: &str) -> Result<Option<Encounter>> {
    conn.query_row(
        "SELECT e.id, e.visit_id, e.patient_id, p.full_name, v.queue_no,
                e.encounter_type, e.status, e.priority,
                COALESCE(e.chief_complaint,''), e.arrived_at
           FROM encounters e
           JOIN visits v ON v.id = e.visit_id
           JOIN patients p ON p.id = e.patient_id
          WHERE e.visit_id = ?1 AND e.deleted_at IS NULL",
        params![visit_id],
        |r| {
            Ok(Encounter {
                id: r.get(0)?,
                visit_id: r.get(1)?,
                patient_id: r.get(2)?,
                patient_name: r.get(3)?,
                queue_no: r.get(4)?,
                encounter_type: r.get(5)?,
                status: r.get(6)?,
                priority: r.get(7)?,
                chief_complaint: r.get(8)?,
                arrived_at: r.get(9)?,
            })
        },
    )
    .optional()
    .map_err(Into::into)
}

/// The live board: open encounters only, longest wait first.
pub fn board(conn: &Connection) -> Result<Vec<Encounter>> {
    let mut stmt = conn.prepare(
        "SELECT e.id, e.visit_id, e.patient_id, p.full_name, v.queue_no,
                e.encounter_type, e.status, e.priority,
                COALESCE(e.chief_complaint,''), e.arrived_at
           FROM encounters e
           JOIN visits v ON v.id = e.visit_id
           JOIN patients p ON p.id = e.patient_id
          WHERE e.deleted_at IS NULL AND e.status != 'completed'
          ORDER BY e.arrived_at, v.queue_no",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Encounter {
            id: r.get(0)?,
            visit_id: r.get(1)?,
            patient_id: r.get(2)?,
            patient_name: r.get(3)?,
            queue_no: r.get(4)?,
            encounter_type: r.get(5)?,
            status: r.get(6)?,
            priority: r.get(7)?,
            chief_complaint: r.get(8)?,
            arrived_at: r.get(9)?,
        })
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(Into::into)
}

/// Move a patient to a station. Writes the projection and the legacy visit in
/// one transaction; the two can never disagree about where a patient is.
pub fn set_status(conn: &Connection, visit_id: &str, station: &str) -> Result<()> {
    let legacy = station_to_legacy(station);
    conn.execute_batch("BEGIN IMMEDIATE;")?;
    let result = (|| {
        let encounter = ensure_encounter(conn, visit_id)?;
        conn.execute(
            "UPDATE encounters SET status = ?2, updated_at = ?3 WHERE id = ?1",
            params![encounter.id, station, now()],
        )?;
        let closed = station == "completed";
        conn.execute(
            "UPDATE visits SET status = ?2,
                    closed_at = CASE WHEN ?3 THEN ?4 ELSE closed_at END
              WHERE id = ?1",
            params![visit_id, legacy, closed, if closed { now() } else { 0 }],
        )?;
        Ok(())
    })();
    match result {
        Ok(()) => conn.execute_batch("COMMIT;")?,
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK;");
            return Err(e);
        }
    }
    Ok(())
}

/// Append a measurement to the polymorphic observation table.
#[allow(clippy::too_many_arguments)]
pub fn add_observation(
    conn: &Connection,
    encounter_id: &str,
    patient_id: &str,
    category: &str,
    code: &str,
    display: &str,
    numeric: Option<f64>,
    text: &str,
    unit: &str,
    flag: &str,
    by: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO observations
            (id, encounter_id, patient_id, category, code, display_name,
             value_numeric, value_text, unit, abnormal_flag, recorded_at, recorded_by)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
        params![
            new_id(),
            encounter_id,
            patient_id,
            category,
            code,
            display,
            numeric,
            text,
            unit,
            flag,
            now(),
            by
        ],
    )?;
    Ok(())
}

pub fn observations(
    conn: &Connection,
    encounter_id: &str,
    category: &str,
) -> Result<Vec<Observation>> {
    let mut stmt = conn.prepare(
        "SELECT id, code, display_name, category, value_numeric,
                COALESCE(value_text,''), COALESCE(unit,''), COALESCE(abnormal_flag,''), recorded_at
           FROM observations
          WHERE encounter_id = ?1 AND category = ?2 AND deleted_at IS NULL
          ORDER BY rowid",
    )?;
    let rows = stmt.query_map(params![encounter_id, category], |r| {
        Ok(Observation {
            id: r.get(0)?,
            code: r.get(1)?,
            display_name: r.get(2)?,
            category: r.get(3)?,
            value_numeric: r.get(4)?,
            value_text: r.get(5)?,
            unit: r.get(6)?,
            abnormal_flag: r.get(7)?,
            recorded_at: r.get(8)?,
        })
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(Into::into)
}

pub fn add_condition(
    conn: &Connection,
    encounter_id: &str,
    patient_id: &str,
    icd10: &str,
    description: &str,
    by: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO conditions
            (id, encounter_id, patient_id, icd10_code, description, recorded_at, recorded_by)
         VALUES (?1,?2,?3,?4,?5,?6,?7)",
        params![
            new_id(),
            encounter_id,
            patient_id,
            icd10,
            description,
            now(),
            by
        ],
    )?;
    Ok(())
}

pub fn conditions(conn: &Connection, encounter_id: &str) -> Result<Vec<Condition>> {
    let mut stmt = conn.prepare(
        "SELECT id, COALESCE(icd10_code,''), description, clinical_status, recorded_at
           FROM conditions WHERE encounter_id = ?1 AND deleted_at IS NULL ORDER BY rowid",
    )?;
    let rows = stmt.query_map(params![encounter_id], |r| {
        Ok(Condition {
            id: r.get(0)?,
            icd10_code: r.get(1)?,
            description: r.get(2)?,
            clinical_status: r.get(3)?,
            recorded_at: r.get(4)?,
        })
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(Into::into)
}

#[allow(clippy::too_many_arguments)]
pub fn add_service_request(
    conn: &Connection,
    encounter_id: &str,
    patient_id: &str,
    code: &str,
    name: &str,
    price_minor: i64,
    line_id: Option<&str>,
    order_id: Option<&str>,
    by: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO service_requests
            (id, encounter_id, patient_id, line_id, order_id, catalog_code, test_name,
             price_minor, ordered_at, ordered_by)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
        params![
            new_id(),
            encounter_id,
            patient_id,
            line_id,
            order_id,
            code,
            name,
            price_minor,
            now(),
            by
        ],
    )?;
    Ok(())
}

pub fn service_requests(conn: &Connection, encounter_id: &str) -> Result<Vec<ServiceRequest>> {
    let mut stmt = conn.prepare(
        "SELECT id, line_id, order_id, catalog_code, test_name, status, price_minor, ordered_at
           FROM service_requests WHERE encounter_id = ?1 AND deleted_at IS NULL ORDER BY rowid",
    )?;
    let rows = stmt.query_map(params![encounter_id], |r| {
        Ok(ServiceRequest {
            id: r.get(0)?,
            line_id: r.get(1)?,
            order_id: r.get(2)?,
            catalog_code: r.get(3)?,
            test_name: r.get(4)?,
            status: r.get(5)?,
            price_minor: r.get(6)?,
            ordered_at: r.get(7)?,
        })
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(Into::into)
}

/// The lab records a sample as taken, but the request is not complete until a
/// result is filed. Completed requests are skipped so a double tap is harmless.
pub fn start_sample(conn: &Connection, request_id: &str) -> Result<()> {
    conn.execute(
        "UPDATE service_requests SET status = 'in_progress'
          WHERE id = ?1 AND status = 'ordered' AND deleted_at IS NULL",
        params![request_id],
    )?;
    Ok(())
}

/// File one laboratory result. One transaction keeps the legacy order, the
/// result row, the FHIR observation and the request status in agreement.
pub fn record_lab_result(
    conn: &Connection,
    request_id: &str,
    value_text: &str,
    unit: &str,
    flag: &str,
    by: &str,
) -> Result<()> {
    super::tx(conn, |conn| {
        let (encounter_id, patient_id, order_id, code, name): (
            String,
            String,
            Option<String>,
            String,
            String,
        ) = conn.query_row(
            "SELECT encounter_id, patient_id, order_id, catalog_code, test_name
               FROM service_requests WHERE id = ?1 AND deleted_at IS NULL",
            params![request_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )?;
        if let Some(order_id) = &order_id {
            conn.execute(
                "INSERT INTO results (id, order_id, value, unit, resulted_at, resulted_by)
                 VALUES (?1,?2,?3,?4,?5,?6)",
                params![new_id(), order_id, value_text, unit, now(), by],
            )?;
            conn.execute(
                "UPDATE orders SET status = 'completed'
                  WHERE id = ?1 AND deleted_at IS NULL",
                params![order_id],
            )?;
        }
        let numeric = value_text.trim().parse::<f64>().ok();
        add_observation(
            conn,
            &encounter_id,
            &patient_id,
            "laboratory",
            &code,
            &name,
            numeric,
            value_text,
            unit,
            flag,
            by,
        )?;
        conn.execute(
            "UPDATE service_requests
                SET status = 'completed', completed_at = ?2
              WHERE id = ?1 AND deleted_at IS NULL",
            params![request_id, now()],
        )?;
        Ok(())
    })
}

/// Requests on this encounter without a filed result. Only laboratory items
/// count; a procedure ordered in the same note must not hold the note open.
pub fn pending_lab_results(conn: &Connection, encounter_id: &str) -> Result<i64> {
    conn.query_row(
        "SELECT COUNT(*) FROM service_requests sr
          WHERE sr.encounter_id = ?1 AND sr.status != 'completed' AND sr.deleted_at IS NULL
            AND (sr.catalog_code IN (SELECT id FROM services WHERE kind = 'lab')
                 OR sr.test_name IN (SELECT name FROM services WHERE kind = 'lab'))",
        params![encounter_id],
        |r| r.get(0),
    )
    .map_err(Into::into)
}

/// The newest abnormal laboratory result on file for a patient. Word-first
/// callouts read this; normal results stay in the chart and never interrupt.
pub fn abnormal_results(
    conn: &Connection,
    patient_id: &str,
    limit: i64,
) -> Result<Vec<Observation>> {
    let mut stmt = conn.prepare(
        "SELECT id, code, display_name, category, value_numeric,
                COALESCE(value_text,''), COALESCE(unit,''), COALESCE(abnormal_flag,''), recorded_at
           FROM observations
          WHERE patient_id = ?1 AND category = 'laboratory'
            AND abnormal_flag IN ('A','H','L','CRIT') AND deleted_at IS NULL
          ORDER BY recorded_at DESC, rowid DESC LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![patient_id, limit], |r| {
        Ok(Observation {
            id: r.get(0)?,
            code: r.get(1)?,
            display_name: r.get(2)?,
            category: r.get(3)?,
            value_numeric: r.get(4)?,
            value_text: r.get(5)?,
            unit: r.get(6)?,
            abnormal_flag: r.get(7)?,
            recorded_at: r.get(8)?,
        })
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(Into::into)
}

#[allow(clippy::too_many_arguments)]
pub fn add_medication_request(
    conn: &Connection,
    encounter_id: &str,
    patient_id: &str,
    code: &str,
    name: &str,
    dosage: &str,
    frequency: &str,
    days: i64,
    quantity: i64,
    instructions: &str,
    unit_price_minor: i64,
    by: &str,
    line_id: Option<&str>,
) -> Result<()> {
    conn.execute(
        "INSERT INTO medication_requests
            (id, encounter_id, patient_id, line_id, drug_code, drug_name, dosage, frequency,
             duration_days, quantity_prescribed, instructions, unit_price_minor, ordered_at, prescriber)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
        params![
            new_id(),
            encounter_id,
            patient_id,
            line_id,
            code,
            name,
            dosage,
            frequency,
            days,
            quantity,
            instructions,
            unit_price_minor,
            now(),
            by
        ],
    )?;
    Ok(())
}

pub fn medication_requests(
    conn: &Connection,
    encounter_id: &str,
) -> Result<Vec<MedicationRequest>> {
    let mut stmt = conn.prepare(
        "SELECT id, line_id, drug_code, drug_name, dosage, frequency, duration_days,
                quantity_prescribed, COALESCE(instructions,''), dispense_status,
                unit_price_minor, ordered_at
           FROM medication_requests WHERE encounter_id = ?1 AND deleted_at IS NULL ORDER BY rowid",
    )?;
    let rows = stmt.query_map(params![encounter_id], |r| {
        Ok(MedicationRequest {
            id: r.get(0)?,
            line_id: r.get(1)?,
            drug_code: r.get(2)?,
            drug_name: r.get(3)?,
            dosage: r.get(4)?,
            frequency: r.get(5)?,
            duration_days: r.get(6)?,
            quantity_prescribed: r.get(7)?,
            instructions: r.get(8)?,
            dispense_status: r.get(9)?,
            unit_price_minor: r.get(10)?,
            ordered_at: r.get(11)?,
        })
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(Into::into)
}

/// Populate the projections from existing rows. Idempotent: safe to call on
/// every start, and safe on a database that has been in use for months.
pub fn backfill(conn: &Connection) -> Result<()> {
    conn.execute_batch("BEGIN IMMEDIATE;")?;
    let result = (|| {
        let visits: Vec<(String,)> = {
            let mut stmt =
                conn.prepare("SELECT id FROM visits WHERE deleted_at IS NULL ORDER BY rowid")?;
            stmt.query_map([], |r| Ok((r.get(0)?,)))?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (visit_id,) in &visits {
            ensure_encounter(conn, visit_id)?;
        }

        // One invoice per encounter, with one item per legacy visit line.
        let pairs: Vec<(String, String, String)> = {
            let mut stmt = conn.prepare(
                "SELECT e.id, l.id, l.visit_id
                   FROM encounters e JOIN visit_lines l ON l.visit_id = e.visit_id
                  WHERE l.deleted_at IS NULL AND e.deleted_at IS NULL ORDER BY l.rowid",
            )?;
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (encounter_id, line_id, visit_id) in &pairs {
            let patient_id: String = conn.query_row(
                "SELECT patient_id FROM encounters WHERE id = ?1",
                params![encounter_id],
                |r| r.get(0),
            )?;
            let missing: i64 = conn.query_row(
                "SELECT COUNT(*) FROM invoice_items WHERE line_id = ?1",
                params![line_id],
                |r| r.get(0),
            )?;
            if missing > 0 {
                continue;
            }
            let (name, kind, price_minor, cost_minor): (String, String, i64, i64) = conn
                .query_row(
                    "SELECT name, kind, price_minor, cost_minor FROM visit_lines WHERE id = ?1",
                    params![line_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )?;
            let invoice_id: Option<String> = conn
                .query_row(
                    "SELECT id FROM invoices WHERE encounter_id = ?1",
                    params![encounter_id],
                    |r| r.get(0),
                )
                .optional()?;
            let invoice_id = match invoice_id {
                Some(id) => id,
                None => {
                    let id = new_id();
                    conn.execute(
                        "INSERT INTO invoices (id, encounter_id, patient_id, total_minor, updated_at)
                         VALUES (?1,?2,?3,?4,?5)",
                        params![id, encounter_id, patient_id, 0_i64, now()],
                    )?;
                    id
                }
            };
            conn.execute(
                "INSERT INTO invoice_items
                    (id, invoice_id, line_id, name, kind, price_minor, cost_minor)
                 VALUES (?1,?2,?3,?4,?5,?6,?7)",
                params![
                    new_id(),
                    invoice_id,
                    line_id,
                    name,
                    kind,
                    price_minor,
                    cost_minor
                ],
            )?;
            conn.execute(
                "UPDATE invoices SET total_minor = total_minor + ?2, updated_at = ?3 WHERE id = ?1",
                params![invoice_id, price_minor, now()],
            )?;
            let _ = visit_id;

            // Drug lines become MedicationRequest projections.
            if kind == "drug" {
                let dose: String = conn.query_row(
                    "SELECT COALESCE(dose,'') FROM visit_lines WHERE id = ?1",
                    params![line_id],
                    |r| r.get(0),
                )?;
                conn.execute(
                    "INSERT INTO medication_requests
                        (id, encounter_id, patient_id, line_id, drug_code, drug_name,
                         dosage, unit_price_minor, ordered_at, prescriber)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,
                             (SELECT COALESCE(opened_by,'') FROM visits WHERE id = ?10))",
                    params![
                        new_id(),
                        encounter_id,
                        patient_id,
                        line_id,
                        line_id,
                        name,
                        dose,
                        price_minor,
                        now(),
                        visit_id
                    ],
                )?;
            }
        }

        // Lab orders become ServiceRequest projections.
        let orders: Vec<(String, String, String, i64, i64, String)> = {
            let mut stmt = conn.prepare(
                "SELECT o.id, e.id, o.name, o.created_at,
                        COALESCE((SELECT price_minor FROM services s WHERE s.name = o.name), 0),
                        e.patient_id
                   FROM orders o JOIN encounters e ON e.visit_id = o.visit_id
                  WHERE o.deleted_at IS NULL ORDER BY o.rowid",
            )?;
            stmt.query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (order_id, encounter_id, name, created, price, patient_id) in &orders {
            let missing: i64 = conn.query_row(
                "SELECT COUNT(*) FROM service_requests WHERE order_id = ?1",
                params![order_id],
                |r| r.get(0),
            )?;
            if missing > 0 {
                continue;
            }
            conn.execute(
                "INSERT INTO service_requests
                    (id, encounter_id, patient_id, order_id, catalog_code, test_name,
                     price_minor, ordered_at, status)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,'ordered')",
                params![
                    new_id(),
                    encounter_id,
                    patient_id,
                    order_id,
                    order_id,
                    name,
                    price,
                    created
                ],
            )?;
        }

        // Legacy vitals become vital-sign observations. Split "120/80" once.
        let vitals: Vec<(String, String, String, String, i64, String)> = {
            let mut stmt = conn.prepare(
                "SELECT e.id, e.patient_id, COALESCE(v.bp,''), COALESCE(v.temperature,''),
                        v.recorded_at, COALESCE(v.recorded_by,'')
                   FROM vitals v JOIN encounters e ON e.visit_id = v.visit_id
                  WHERE v.deleted_at IS NULL ORDER BY v.rowid",
            )?;
            stmt.query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (encounter_id, patient_id, bp, temp, recorded, by) in &vitals {
            let empty: i64 = conn.query_row(
                "SELECT COUNT(*) FROM observations
                  WHERE encounter_id = ?1 AND code = 'TEMP'",
                params![encounter_id],
                |r| r.get(0),
            )?;
            if empty > 0 {
                continue;
            }
            if !temp.is_empty() {
                if let Ok(n) = temp.parse::<f64>() {
                    add_observation(
                        conn,
                        encounter_id,
                        patient_id,
                        "vital-signs",
                        "TEMP",
                        "Body Temperature",
                        Some(n),
                        temp,
                        "°C",
                        if n > DEFAULT_TEMP_HIGH { "H" } else { "" },
                        by,
                    )?;
                }
            }
            if let Some((sys, dia)) = bp.split_once('/') {
                if let (Ok(s), Ok(d)) = (sys.trim().parse::<f64>(), dia.trim().parse::<f64>()) {
                    add_observation(
                        conn,
                        encounter_id,
                        patient_id,
                        "vital-signs",
                        "BP_SYS",
                        "Systolic Blood Pressure",
                        Some(s),
                        sys.trim(),
                        "mmHg",
                        if s > DEFAULT_SYSTOLIC_HIGH { "H" } else { "" },
                        by,
                    )?;
                    add_observation(
                        conn,
                        encounter_id,
                        patient_id,
                        "vital-signs",
                        "BP_DIA",
                        "Diastolic Blood Pressure",
                        Some(d),
                        dia.trim(),
                        "mmHg",
                        if d > DEFAULT_DIASTOLIC_HIGH { "H" } else { "" },
                        by,
                    )?;
                }
            }
            let _ = recorded;
        }

        // Lab results become laboratory observations.
        let results: Vec<(String, String, String, String, i64)> = {
            let mut stmt = conn.prepare(
                "SELECT e.id, e.patient_id, o.name, r.value, r.resulted_at
                   FROM results r JOIN orders o ON o.id = r.order_id
                   JOIN encounters e ON e.visit_id = o.visit_id
                  WHERE r.deleted_at IS NULL ORDER BY r.rowid",
            )?;
            stmt.query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (encounter_id, patient_id, name, value, at) in &results {
            let exists: i64 = conn.query_row(
                "SELECT COUNT(*) FROM observations
                  WHERE encounter_id = ?1 AND category = 'laboratory' AND display_name = ?2",
                params![encounter_id, name],
                |r| r.get(0),
            )?;
            if exists > 0 {
                continue;
            }
            let numeric = value.parse::<f64>().ok();
            add_observation(
                conn,
                encounter_id,
                patient_id,
                "laboratory",
                name,
                name,
                numeric,
                value,
                "",
                "",
                "lab",
            )?;
            let _ = at;
        }
        Ok(())
    })();
    match result {
        Ok(()) => conn.execute_batch("COMMIT;")?,
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK;");
            return Err(e);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{MIGRATIONS, create_patient, create_visit};
    use storage::Store;

    fn store() -> Store {
        let mut store = Store::open_in_memory().expect("store");
        store.migrate(MIGRATIONS).expect("migrate");
        store
    }

    #[test]
    fn status_writes_move_both_tables_together() {
        let store = store();
        let patient = create_patient(store.conn(), "Sarah N.", "0700000000", Some(28), "F", "")
            .expect("patient");
        let visit = create_visit(store.conn(), &patient.id, "doctor", "Mary").expect("visit");
        backfill(store.conn()).expect("backfill");

        set_status(store.conn(), &visit.id, "doctor").expect("to doctor");
        let encounter = encounter_by_visit(store.conn(), &visit.id)
            .expect("query")
            .expect("present");
        assert_eq!(encounter.status, "doctor");
        let legacy: String = store
            .conn()
            .query_row(
                "SELECT status FROM visits WHERE id = ?1",
                params![visit.id],
                |r| r.get(0),
            )
            .expect("legacy status");
        assert_eq!(legacy, "with_doctor");
        assert_eq!(board(store.conn()).expect("board").len(), 1);

        set_status(store.conn(), &visit.id, "completed").expect("complete");
        assert!(board(store.conn()).expect("board").is_empty());
    }

    #[test]
    fn backfill_is_idempotent_and_splits_bp() {
        let store = store();
        let patient = create_patient(store.conn(), "Anna N.", "0712000000", Some(34), "F", "")
            .expect("patient");
        let visit = create_visit(store.conn(), &patient.id, "test", "Mary").expect("visit");
        store
            .conn()
            .execute(
                "INSERT INTO vitals (id, visit_id, bp, temperature, recorded_at, recorded_by)
                 VALUES ('v1',?1,'120/80','38.4',?2,'Mary')",
                params![visit.id, now()],
            )
            .expect("vitals");
        backfill(store.conn()).expect("first");
        backfill(store.conn()).expect("second");
        let encounter = encounter_by_visit(store.conn(), &visit.id)
            .expect("query")
            .expect("present");
        let vitals = observations(store.conn(), &encounter.id, "vital-signs").expect("vitals");
        assert_eq!(vitals.len(), 3);
        assert!(
            vitals
                .iter()
                .any(|o| o.code == "BP_SYS" && o.value_numeric == Some(120.0))
        );
        assert!(
            vitals
                .iter()
                .any(|o| o.code == "TEMP" && o.abnormal_flag == "H")
        );
    }
}
