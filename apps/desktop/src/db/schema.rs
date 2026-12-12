use storage::Migration;

/// Arbitrary, permanent, never derived from the product name.
pub const APPLICATION_ID: i64 = 1_948_337_211;

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "create_clinic",
        sql: r#"
            CREATE TABLE IF NOT EXISTS patients (
                id          TEXT PRIMARY KEY,
                full_name   TEXT NOT NULL,
                phone       TEXT,
                age         INTEGER,
                sex         TEXT,
                allergies   TEXT,
                notes       TEXT,
                archived    INTEGER NOT NULL DEFAULT 0,
                origin      TEXT NOT NULL DEFAULT 'local',
                lamport     INTEGER NOT NULL DEFAULT 0,
                deleted_at  TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_patients_name  ON patients(full_name);
            CREATE INDEX IF NOT EXISTS idx_patients_phone ON patients(phone);

            CREATE TABLE IF NOT EXISTS visits (
                id          TEXT PRIMARY KEY,
                patient_id  TEXT NOT NULL REFERENCES patients(id),
                queue_no    INTEGER NOT NULL,
                opened_at   INTEGER NOT NULL,
                opened_by   TEXT,
                reason      TEXT NOT NULL DEFAULT 'doctor',
                status      TEXT NOT NULL DEFAULT 'waiting',
                closed_at   INTEGER,
                origin      TEXT NOT NULL DEFAULT 'local',
                lamport     INTEGER NOT NULL DEFAULT 0,
                deleted_at  TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_visits_status ON visits(status);
            CREATE INDEX IF NOT EXISTS idx_visits_day    ON visits(opened_at);

            CREATE TABLE IF NOT EXISTS visit_lines (
                id                  TEXT PRIMARY KEY,
                visit_id            TEXT NOT NULL REFERENCES visits(id),
                kind                TEXT NOT NULL,
                name                TEXT NOT NULL,
                price_minor         INTEGER NOT NULL DEFAULT 0,
                collect_before      INTEGER NOT NULL DEFAULT 0,
                dose                TEXT,
                instructions        TEXT,
                prescriber          TEXT,
                source              TEXT,
                waived_by           TEXT,
                waived_reason       TEXT,
                delivered_at        INTEGER,
                delivered_by        TEXT,
                origin              TEXT NOT NULL DEFAULT 'local',
                lamport             INTEGER NOT NULL DEFAULT 0,
                deleted_at          TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_lines_visit ON visit_lines(visit_id);

            CREATE TABLE IF NOT EXISTS payments (
                id            TEXT PRIMARY KEY,
                visit_id      TEXT NOT NULL REFERENCES visits(id),
                method        TEXT NOT NULL,
                received_at   INTEGER NOT NULL,
                received_by   TEXT,
                note          TEXT,
                reversed_by   TEXT,
                origin        TEXT NOT NULL DEFAULT 'local',
                lamport       INTEGER NOT NULL DEFAULT 0,
                deleted_at    TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_payments_visit ON payments(visit_id);

            CREATE TABLE IF NOT EXISTS payment_lines (
                id            TEXT PRIMARY KEY,
                payment_id    TEXT NOT NULL REFERENCES payments(id),
                visit_line_id TEXT NOT NULL REFERENCES visit_lines(id),
                amount_minor  INTEGER NOT NULL,
                origin        TEXT NOT NULL DEFAULT 'local',
                lamport       INTEGER NOT NULL DEFAULT 0,
                deleted_at    TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_payment_lines_line ON payment_lines(visit_line_id);

            CREATE TABLE IF NOT EXISTS encounter_notes (
                id          TEXT PRIMARY KEY,
                visit_id    TEXT NOT NULL REFERENCES visits(id),
                author      TEXT NOT NULL,
                section     TEXT NOT NULL,
                body        TEXT NOT NULL,
                created_at  INTEGER NOT NULL,
                signed      INTEGER NOT NULL DEFAULT 0,
                origin      TEXT NOT NULL DEFAULT 'local',
                lamport     INTEGER NOT NULL DEFAULT 0,
                deleted_at  TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_notes_visit ON encounter_notes(visit_id);

            CREATE TABLE IF NOT EXISTS vitals (
                id          TEXT PRIMARY KEY,
                visit_id    TEXT NOT NULL REFERENCES visits(id),
                bp          TEXT,
                pulse       TEXT,
                temperature TEXT,
                recorded_at INTEGER NOT NULL,
                recorded_by TEXT,
                origin      TEXT NOT NULL DEFAULT 'local',
                lamport     INTEGER NOT NULL DEFAULT 0,
                deleted_at  TEXT
            );

            CREATE TABLE IF NOT EXISTS orders (
                id          TEXT PRIMARY KEY,
                visit_id    TEXT NOT NULL REFERENCES visits(id),
                name        TEXT NOT NULL,
                status      TEXT NOT NULL DEFAULT 'ordered',
                ordered_by  TEXT,
                created_at  INTEGER NOT NULL,
                origin      TEXT NOT NULL DEFAULT 'local',
                lamport     INTEGER NOT NULL DEFAULT 0,
                deleted_at  TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_orders_visit ON orders(visit_id);

            CREATE TABLE IF NOT EXISTS results (
                id          TEXT PRIMARY KEY,
                order_id    TEXT NOT NULL REFERENCES orders(id),
                value       TEXT NOT NULL,
                unit        TEXT,
                resulted_at INTEGER NOT NULL,
                resulted_by TEXT,
                origin      TEXT NOT NULL DEFAULT 'local',
                lamport     INTEGER NOT NULL DEFAULT 0,
                deleted_at  TEXT
            );

            CREATE TABLE IF NOT EXISTS services (
                id                      TEXT PRIMARY KEY,
                name                    TEXT NOT NULL,
                kind                    TEXT NOT NULL,
                price_minor             INTEGER NOT NULL DEFAULT 0,
                collect_before          INTEGER NOT NULL DEFAULT 0,
                requires_prescription   INTEGER NOT NULL DEFAULT 0,
                archived                INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS staff (
                id            TEXT PRIMARY KEY,
                name          TEXT NOT NULL,
                role          TEXT NOT NULL,
                pin_hash      TEXT,
                active        INTEGER NOT NULL DEFAULT 1
            );

            INSERT OR IGNORE INTO services (id, name, kind, price_minor, collect_before, requires_prescription) VALUES
                ('svc-consult',   'Consultation', 'consultation',     0, 0, 0),
                ('svc-malaria',   'Malaria test', 'lab',           2000, 1, 0),
                ('svc-cbc',       'Full CBC',     'lab',           4500, 1, 0),
                ('svc-artemether','Artemether',   'drug',          3500, 1, 1),
                ('svc-dressing',  'Dressing',     'service',       1000, 0, 0),
                ('svc-vaccine',   'Vaccination',  'service',          0, 0, 0);

            INSERT OR IGNORE INTO staff (id, name, role) VALUES
                ('staff-front', 'Mary', 'front'),
                ('staff-doc',   'Dr A', 'clinician'),
                ('staff-owner', 'Owner', 'owner');
        "#,
    },
    Migration {
        version: 2,
        name: "service_costs",
        sql: r#"
            ALTER TABLE services ADD COLUMN cost_minor INTEGER NOT NULL DEFAULT 0;
            ALTER TABLE visit_lines ADD COLUMN cost_minor INTEGER NOT NULL DEFAULT 0;
        "#,
    },
    Migration {
        version: 3,
        name: "fhir_alignment",
        sql: r#"
            -- Additive projections for the hybrid UI and future FHIR export.
            -- The v1 ledgers remain authoritative; these tables mirror them and
            -- add the clinical vocabulary (conditions, orders, prescriptions).
            -- Money stays in integer minor units. No mutable paid flags: a
            -- line's status is still derived from payment_lines at read time.

            CREATE TABLE IF NOT EXISTS encounters (
                id                  TEXT PRIMARY KEY,
                visit_id            TEXT UNIQUE NOT NULL REFERENCES visits(id),
                patient_id          TEXT NOT NULL REFERENCES patients(id),
                encounter_type      TEXT NOT NULL DEFAULT 'outpatient',
                status              TEXT NOT NULL DEFAULT 'waiting',
                priority            TEXT NOT NULL DEFAULT 'routine',
                chief_complaint     TEXT,
                clinical_notes      TEXT,
                attending_staff_id  TEXT,
                arrived_at          INTEGER NOT NULL,
                updated_at          INTEGER NOT NULL,
                origin              TEXT NOT NULL DEFAULT 'local',
                lamport             INTEGER NOT NULL DEFAULT 0,
                deleted_at          TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_encounters_status  ON encounters(status);
            CREATE INDEX IF NOT EXISTS idx_encounters_arrived ON encounters(arrived_at);

            CREATE TABLE IF NOT EXISTS observations (
                id              TEXT PRIMARY KEY,
                encounter_id    TEXT NOT NULL REFERENCES encounters(id),
                patient_id      TEXT NOT NULL REFERENCES patients(id),
                category        TEXT NOT NULL CHECK(category IN ('vital-signs','laboratory')),
                code            TEXT NOT NULL,
                display_name    TEXT NOT NULL,
                value_numeric   REAL,
                value_text      TEXT,
                unit            TEXT,
                abnormal_flag   TEXT,
                recorded_at     INTEGER NOT NULL,
                recorded_by     TEXT,
                origin          TEXT NOT NULL DEFAULT 'local',
                lamport         INTEGER NOT NULL DEFAULT 0,
                deleted_at      TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_observations_encounter ON observations(encounter_id);
            CREATE INDEX IF NOT EXISTS idx_observations_category  ON observations(category);

            CREATE TABLE IF NOT EXISTS conditions (
                id              TEXT PRIMARY KEY,
                encounter_id    TEXT NOT NULL REFERENCES encounters(id),
                patient_id      TEXT NOT NULL REFERENCES patients(id),
                icd10_code      TEXT,
                description     TEXT NOT NULL,
                clinical_status TEXT NOT NULL DEFAULT 'active',
                recorded_at     INTEGER NOT NULL,
                recorded_by     TEXT,
                origin          TEXT NOT NULL DEFAULT 'local',
                lamport         INTEGER NOT NULL DEFAULT 0,
                deleted_at      TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_conditions_encounter ON conditions(encounter_id);

            CREATE TABLE IF NOT EXISTS service_requests (
                id              TEXT PRIMARY KEY,
                encounter_id    TEXT NOT NULL REFERENCES encounters(id),
                patient_id      TEXT NOT NULL REFERENCES patients(id),
                order_id        TEXT REFERENCES orders(id),
                catalog_code    TEXT NOT NULL,
                test_name       TEXT NOT NULL,
                status          TEXT NOT NULL DEFAULT 'ordered',
                price_minor     INTEGER NOT NULL DEFAULT 0,
                ordered_at      INTEGER NOT NULL,
                completed_at    INTEGER,
                ordered_by      TEXT,
                origin          TEXT NOT NULL DEFAULT 'local',
                lamport         INTEGER NOT NULL DEFAULT 0,
                deleted_at      TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_service_requests_encounter ON service_requests(encounter_id);

            CREATE TABLE IF NOT EXISTS medication_requests (
                id                  TEXT PRIMARY KEY,
                encounter_id        TEXT NOT NULL REFERENCES encounters(id),
                patient_id          TEXT NOT NULL REFERENCES patients(id),
                line_id             TEXT REFERENCES visit_lines(id),
                drug_code           TEXT NOT NULL,
                drug_name           TEXT NOT NULL,
                dosage              TEXT NOT NULL DEFAULT '',
                frequency           TEXT NOT NULL DEFAULT '',
                duration_days       INTEGER NOT NULL DEFAULT 0,
                quantity_prescribed INTEGER NOT NULL DEFAULT 0,
                instructions        TEXT,
                dispense_status     TEXT NOT NULL DEFAULT 'pending',
                unit_price_minor    INTEGER NOT NULL DEFAULT 0,
                ordered_at          INTEGER NOT NULL,
                prescriber          TEXT,
                origin              TEXT NOT NULL DEFAULT 'local',
                lamport             INTEGER NOT NULL DEFAULT 0,
                deleted_at          TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_medication_requests_encounter ON medication_requests(encounter_id);

            CREATE TABLE IF NOT EXISTS invoices (
                id              TEXT PRIMARY KEY,
                encounter_id    TEXT NOT NULL REFERENCES encounters(id),
                patient_id      TEXT NOT NULL REFERENCES patients(id),
                total_minor     INTEGER NOT NULL DEFAULT 0,
                updated_at      INTEGER NOT NULL,
                origin          TEXT NOT NULL DEFAULT 'local',
                lamport         INTEGER NOT NULL DEFAULT 0,
                deleted_at      TEXT
            );

            CREATE TABLE IF NOT EXISTS invoice_items (
                id          TEXT PRIMARY KEY,
                invoice_id  TEXT NOT NULL REFERENCES invoices(id),
                line_id     TEXT NOT NULL REFERENCES visit_lines(id),
                name        TEXT NOT NULL,
                kind        TEXT NOT NULL,
                price_minor INTEGER NOT NULL,
                cost_minor  INTEGER NOT NULL DEFAULT 0,
                origin      TEXT NOT NULL DEFAULT 'local',
                lamport     INTEGER NOT NULL DEFAULT 0,
                deleted_at  TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_invoice_items_invoice ON invoice_items(invoice_id);
        "#,
    },
    Migration {
        version: 4,
        name: "lab_results_and_consult_drafts",
        sql: r#"
            -- A service request now points at the legacy visit line it came
            -- from, so the lab can file a result against the exact row the
            -- doctor sees instead of matching on a name.
            ALTER TABLE service_requests ADD COLUMN line_id TEXT REFERENCES visit_lines(id);
            CREATE INDEX IF NOT EXISTS idx_service_requests_line ON service_requests(line_id);

            -- An uncommitted consultation note. This is working state, not a
            -- clinical record: it is written when a doctor orders a lab test
            -- and holds the consult, then consumed when the note is signed.
            -- Append-only; `consumed_at` marks the version that became a note.
            CREATE TABLE IF NOT EXISTS consult_drafts (
                id           TEXT PRIMARY KEY,
                encounter_id TEXT NOT NULL REFERENCES encounters(id),
                payload_json TEXT NOT NULL,
                saved_at     INTEGER NOT NULL,
                saved_by     TEXT,
                consumed_at  INTEGER,
                origin       TEXT NOT NULL DEFAULT 'local',
                lamport      INTEGER NOT NULL DEFAULT 0,
                deleted_at   TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_consult_drafts_encounter
                ON consult_drafts(encounter_id);
        "#,
    },
    Migration {
        version: 5,
        name: "lab_pharmacy_stock",
        sql: r#"
            -- Stock-lite and part dispensing. One on-hand count and one expiry
            -- date per service; `NULL` stock means "not tracked yet" so seeded
            -- drugs keep working. Dispensing is append-only in `dispenses`.
            ALTER TABLE services ADD COLUMN stock_on_hand INTEGER;
            ALTER TABLE services ADD COLUMN expiry_date TEXT;
            ALTER TABLE visit_lines ADD COLUMN service_id TEXT;
            ALTER TABLE visit_lines ADD COLUMN quantity_prescribed INTEGER NOT NULL DEFAULT 0;
            ALTER TABLE visit_lines ADD COLUMN quantity_given INTEGER NOT NULL DEFAULT 0;
            CREATE INDEX IF NOT EXISTS idx_lines_service ON visit_lines(service_id);
            CREATE TABLE IF NOT EXISTS dispenses (
                id          TEXT PRIMARY KEY,
                line_id     TEXT NOT NULL REFERENCES visit_lines(id),
                service_id  TEXT,
                quantity    INTEGER NOT NULL,
                given_by    TEXT,
                given_at    INTEGER NOT NULL,
                origin      TEXT NOT NULL DEFAULT 'local',
                lamport     INTEGER NOT NULL DEFAULT 0,
                deleted_at  TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_dispenses_line ON dispenses(line_id);

            -- Best-effort backfill from the projections the older app wrote.
            UPDATE visit_lines
               SET service_id = (SELECT sr.catalog_code FROM service_requests sr
                                  WHERE sr.line_id = visit_lines.id LIMIT 1)
             WHERE service_id IS NULL;
            UPDATE visit_lines
               SET service_id = (SELECT id FROM services s WHERE s.name = visit_lines.name)
             WHERE service_id IS NULL;
            -- COALESCE matters: most lines (labs, consults, anything ordered
            -- before medication requests existed) have no row to copy from,
            -- and a NULL here would trip the NOT NULL on the new column.
            UPDATE visit_lines
               SET quantity_prescribed = COALESCE((SELECT mr.quantity_prescribed
                                            FROM medication_requests mr
                                           WHERE mr.line_id = visit_lines.id LIMIT 1), 0)
             WHERE quantity_prescribed = 0;
            UPDATE visit_lines
               SET quantity_given = quantity_prescribed
             WHERE delivered_at IS NOT NULL AND quantity_prescribed > 0;

            INSERT OR IGNORE INTO staff (id, name, role) VALUES
                ('staff-lab', 'Lab', 'lab'),
                ('staff-pharmacy', 'Pharmacy', 'pharmacy');
        "#,
    },
    Migration {
        version: 7,
        name: "visit_diagnoses_and_line_icd10",
        sql: r#"
            -- Append-only diagnosis records; corrections are reversing rows.
            CREATE TABLE IF NOT EXISTS visit_diagnoses (
                id                      TEXT PRIMARY KEY,
                visit_id                TEXT NOT NULL REFERENCES visits(id),
                icd10_code              TEXT NOT NULL,
                icd10_title_snapshot    TEXT NOT NULL,
                clinician_term_snapshot TEXT NOT NULL,
                is_primary              INTEGER NOT NULL DEFAULT 0,
                recorded_at             TEXT NOT NULL,
                recorded_by             TEXT NOT NULL,
                reverses_id             TEXT REFERENCES visit_diagnoses(id),
                origin                  TEXT NOT NULL DEFAULT 'local',
                lamport                 INTEGER NOT NULL DEFAULT 0,
                deleted_at              TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_visit_diagnoses_visit ON visit_diagnoses(visit_id);

            -- Silently link billable visit lines to their diagnosis & ICD-10 snapshot.
            ALTER TABLE visit_lines ADD COLUMN diagnosis_id TEXT;
            ALTER TABLE visit_lines ADD COLUMN icd10_code_snapshot TEXT;
            CREATE INDEX IF NOT EXISTS idx_lines_diagnosis ON visit_lines(diagnosis_id);
        "#,
    },
    Migration {
        version: 8,
        name: "results_lab_snapshots",
        sql: r#"
            ALTER TABLE results ADD COLUMN test_code_snapshot TEXT;
            ALTER TABLE results ADD COLUMN unit_snapshot TEXT;
            ALTER TABLE results ADD COLUMN ref_range_snapshot TEXT;
        "#,
    },
];
