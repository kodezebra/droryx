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
    Migration {
        version: 9,
        name: "sync_foundation",
        sql: r#"
            -- One local feed counter and one stable origin per install. The
            -- counter is both the pull cursor and this device's Lamport clock;
            -- triggers below stamp it on every write, so scattered write paths
            -- need no changes. Recursive triggers are off, so a trigger's own
            -- UPDATE cannot fire the trigger again.
            CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
            INSERT OR IGNORE INTO meta (key, value) VALUES
                ('device_id', lower(hex(randomblob(16)))), ('sync_seq', '0');

            CREATE TABLE IF NOT EXISTS sync_peers (
                id TEXT PRIMARY KEY, name TEXT NOT NULL DEFAULT '',
                host TEXT NOT NULL, port INTEGER NOT NULL, token TEXT NOT NULL,
                last_pulled_seq INTEGER NOT NULL DEFAULT 0,
                last_seen_at TEXT, last_error TEXT,
                created_at TEXT NOT NULL DEFAULT (datetime('now'))
            );

            -- Catalog edits travel too; a line keeps its own snapshots.
            ALTER TABLE services ADD COLUMN origin TEXT NOT NULL DEFAULT 'local';
            ALTER TABLE services ADD COLUMN lamport INTEGER NOT NULL DEFAULT 0;
            ALTER TABLE services ADD COLUMN deleted_at TEXT;
            ALTER TABLE services ADD COLUMN sync_seq INTEGER;
            ALTER TABLE patients ADD COLUMN sync_seq INTEGER;
            ALTER TABLE visits ADD COLUMN sync_seq INTEGER;
            ALTER TABLE visit_lines ADD COLUMN sync_seq INTEGER;
            ALTER TABLE payments ADD COLUMN sync_seq INTEGER;
            ALTER TABLE payment_lines ADD COLUMN sync_seq INTEGER;
            ALTER TABLE encounter_notes ADD COLUMN sync_seq INTEGER;
            ALTER TABLE vitals ADD COLUMN sync_seq INTEGER;
            ALTER TABLE orders ADD COLUMN sync_seq INTEGER;
            ALTER TABLE results ADD COLUMN sync_seq INTEGER;
            ALTER TABLE encounters ADD COLUMN sync_seq INTEGER;
            ALTER TABLE observations ADD COLUMN sync_seq INTEGER;
            ALTER TABLE conditions ADD COLUMN sync_seq INTEGER;
            ALTER TABLE service_requests ADD COLUMN sync_seq INTEGER;
            ALTER TABLE medication_requests ADD COLUMN sync_seq INTEGER;
            ALTER TABLE visit_diagnoses ADD COLUMN sync_seq INTEGER;
            ALTER TABLE dispenses ADD COLUMN sync_seq INTEGER;

            CREATE INDEX IF NOT EXISTS sync_patients_seq ON patients(sync_seq) WHERE sync_seq IS NOT NULL;
            CREATE INDEX IF NOT EXISTS sync_visits_seq ON visits(sync_seq) WHERE sync_seq IS NOT NULL;
            CREATE INDEX IF NOT EXISTS sync_visit_lines_seq ON visit_lines(sync_seq) WHERE sync_seq IS NOT NULL;
            CREATE INDEX IF NOT EXISTS sync_payments_seq ON payments(sync_seq) WHERE sync_seq IS NOT NULL;
            CREATE INDEX IF NOT EXISTS sync_payment_lines_seq ON payment_lines(sync_seq) WHERE sync_seq IS NOT NULL;
            CREATE INDEX IF NOT EXISTS sync_encounter_notes_seq ON encounter_notes(sync_seq) WHERE sync_seq IS NOT NULL;
            CREATE INDEX IF NOT EXISTS sync_vitals_seq ON vitals(sync_seq) WHERE sync_seq IS NOT NULL;
            CREATE INDEX IF NOT EXISTS sync_orders_seq ON orders(sync_seq) WHERE sync_seq IS NOT NULL;
            CREATE INDEX IF NOT EXISTS sync_results_seq ON results(sync_seq) WHERE sync_seq IS NOT NULL;
            CREATE INDEX IF NOT EXISTS sync_encounters_seq ON encounters(sync_seq) WHERE sync_seq IS NOT NULL;
            CREATE INDEX IF NOT EXISTS sync_observations_seq ON observations(sync_seq) WHERE sync_seq IS NOT NULL;
            CREATE INDEX IF NOT EXISTS sync_conditions_seq ON conditions(sync_seq) WHERE sync_seq IS NOT NULL;
            CREATE INDEX IF NOT EXISTS sync_service_requests_seq ON service_requests(sync_seq) WHERE sync_seq IS NOT NULL;
            CREATE INDEX IF NOT EXISTS sync_medication_requests_seq ON medication_requests(sync_seq) WHERE sync_seq IS NOT NULL;
            CREATE INDEX IF NOT EXISTS sync_visit_diagnoses_seq ON visit_diagnoses(sync_seq) WHERE sync_seq IS NOT NULL;
            CREATE INDEX IF NOT EXISTS sync_dispenses_seq ON dispenses(sync_seq) WHERE sync_seq IS NOT NULL;
            CREATE INDEX IF NOT EXISTS sync_services_seq ON services(sync_seq) WHERE sync_seq IS NOT NULL;

            CREATE TRIGGER IF NOT EXISTS sync_patients_ai AFTER INSERT ON patients BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE patients SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = CASE WHEN NEW.origin = 'local' THEN (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') ELSE NEW.lamport END WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_patients_au AFTER UPDATE ON patients BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE patients SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_visits_ai AFTER INSERT ON visits BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE visits SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = CASE WHEN NEW.origin = 'local' THEN (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') ELSE NEW.lamport END WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_visits_au AFTER UPDATE ON visits BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE visits SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_visit_lines_ai AFTER INSERT ON visit_lines BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE visit_lines SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = CASE WHEN NEW.origin = 'local' THEN (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') ELSE NEW.lamport END WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_visit_lines_au AFTER UPDATE ON visit_lines BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE visit_lines SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_payments_ai AFTER INSERT ON payments BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE payments SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = CASE WHEN NEW.origin = 'local' THEN (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') ELSE NEW.lamport END WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_payments_au AFTER UPDATE ON payments BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE payments SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_payment_lines_ai AFTER INSERT ON payment_lines BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE payment_lines SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = CASE WHEN NEW.origin = 'local' THEN (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') ELSE NEW.lamport END WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_payment_lines_au AFTER UPDATE ON payment_lines BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE payment_lines SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_encounter_notes_ai AFTER INSERT ON encounter_notes BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE encounter_notes SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = CASE WHEN NEW.origin = 'local' THEN (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') ELSE NEW.lamport END WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_encounter_notes_au AFTER UPDATE ON encounter_notes BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE encounter_notes SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_vitals_ai AFTER INSERT ON vitals BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE vitals SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = CASE WHEN NEW.origin = 'local' THEN (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') ELSE NEW.lamport END WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_vitals_au AFTER UPDATE ON vitals BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE vitals SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_orders_ai AFTER INSERT ON orders BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE orders SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = CASE WHEN NEW.origin = 'local' THEN (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') ELSE NEW.lamport END WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_orders_au AFTER UPDATE ON orders BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE orders SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_results_ai AFTER INSERT ON results BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE results SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = CASE WHEN NEW.origin = 'local' THEN (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') ELSE NEW.lamport END WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_results_au AFTER UPDATE ON results BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE results SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_encounters_ai AFTER INSERT ON encounters BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE encounters SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = CASE WHEN NEW.origin = 'local' THEN (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') ELSE NEW.lamport END WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_encounters_au AFTER UPDATE ON encounters BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE encounters SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_observations_ai AFTER INSERT ON observations BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE observations SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = CASE WHEN NEW.origin = 'local' THEN (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') ELSE NEW.lamport END WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_observations_au AFTER UPDATE ON observations BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE observations SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_conditions_ai AFTER INSERT ON conditions BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE conditions SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = CASE WHEN NEW.origin = 'local' THEN (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') ELSE NEW.lamport END WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_conditions_au AFTER UPDATE ON conditions BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE conditions SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_service_requests_ai AFTER INSERT ON service_requests BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE service_requests SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = CASE WHEN NEW.origin = 'local' THEN (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') ELSE NEW.lamport END WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_service_requests_au AFTER UPDATE ON service_requests BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE service_requests SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_medication_requests_ai AFTER INSERT ON medication_requests BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE medication_requests SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = CASE WHEN NEW.origin = 'local' THEN (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') ELSE NEW.lamport END WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_medication_requests_au AFTER UPDATE ON medication_requests BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE medication_requests SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_visit_diagnoses_ai AFTER INSERT ON visit_diagnoses BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE visit_diagnoses SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = CASE WHEN NEW.origin = 'local' THEN (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') ELSE NEW.lamport END WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_visit_diagnoses_au AFTER UPDATE ON visit_diagnoses BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE visit_diagnoses SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_dispenses_ai AFTER INSERT ON dispenses BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE dispenses SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = CASE WHEN NEW.origin = 'local' THEN (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') ELSE NEW.lamport END WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_dispenses_au AFTER UPDATE ON dispenses BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE dispenses SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_services_ai AFTER INSERT ON services BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE services SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = CASE WHEN NEW.origin = 'local' THEN (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') ELSE NEW.lamport END WHERE id = NEW.id; END;
            CREATE TRIGGER IF NOT EXISTS sync_services_au AFTER UPDATE ON services BEGIN UPDATE meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT) WHERE key = 'sync_seq'; UPDATE services SET sync_seq = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq'), origin = CASE WHEN NEW.origin = 'local' THEN (SELECT value FROM meta WHERE key = 'device_id') ELSE NEW.origin END, lamport = (SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'sync_seq') WHERE id = NEW.id; END;

            -- Backfill every pre-sync row. The old sentinel makes the trigger
            -- assign a real origin, lamport and cursor in rowid order.

            UPDATE patients SET origin = 'local' WHERE sync_seq IS NULL;
            UPDATE visits SET origin = 'local' WHERE sync_seq IS NULL;
            UPDATE visit_lines SET origin = 'local' WHERE sync_seq IS NULL;
            UPDATE payments SET origin = 'local' WHERE sync_seq IS NULL;
            UPDATE payment_lines SET origin = 'local' WHERE sync_seq IS NULL;
            UPDATE encounter_notes SET origin = 'local' WHERE sync_seq IS NULL;
            UPDATE vitals SET origin = 'local' WHERE sync_seq IS NULL;
            UPDATE orders SET origin = 'local' WHERE sync_seq IS NULL;
            UPDATE results SET origin = 'local' WHERE sync_seq IS NULL;
            UPDATE encounters SET origin = 'local' WHERE sync_seq IS NULL;
            UPDATE observations SET origin = 'local' WHERE sync_seq IS NULL;
            UPDATE conditions SET origin = 'local' WHERE sync_seq IS NULL;
            UPDATE service_requests SET origin = 'local' WHERE sync_seq IS NULL;
            UPDATE medication_requests SET origin = 'local' WHERE sync_seq IS NULL;
            UPDATE visit_diagnoses SET origin = 'local' WHERE sync_seq IS NULL;
            UPDATE dispenses SET origin = 'local' WHERE sync_seq IS NULL;
            UPDATE services SET origin = 'local' WHERE sync_seq IS NULL;
        "#,
    },
    Migration {
        version: 10,
        name: "staff_auth",
        sql: r#"
            -- Staff credentials, ported from the POS schema (its migration 5):
            -- the PHC string lives in `credential`, `kind` picks the keyboard,
            -- and `login_attempts` is local wall-clock policy that never syncs.
            -- `staff.role` stays the primary hat; `staff_hats` is every hat a
            -- person holds. Audit ids are plain TEXT with no FK on purpose:
            -- staff never syncs, so a peer receiving a payment must not fail
            -- on a person it does not know — the name+hat snapshot is the fact.
            ALTER TABLE staff RENAME COLUMN pin_hash TO credential;
            ALTER TABLE staff ADD COLUMN kind TEXT NOT NULL DEFAULT 'pin'
                CHECK (kind IN ('pin', 'password'));

            CREATE UNIQUE INDEX IF NOT EXISTS staff_name ON staff (name COLLATE NOCASE);
            CREATE UNIQUE INDEX IF NOT EXISTS staff_one_owner
                ON staff (role) WHERE role = 'owner';

            CREATE TABLE IF NOT EXISTS staff_hats (
                staff_id   TEXT NOT NULL REFERENCES staff(id),
                role       TEXT NOT NULL CHECK (role IN ('front', 'clinician', 'lab', 'pharmacy', 'owner')),
                is_primary INTEGER NOT NULL DEFAULT 0 CHECK (is_primary IN (0, 1)),
                PRIMARY KEY (staff_id, role)
            );
            INSERT OR IGNORE INTO staff_hats (staff_id, role, is_primary)
                SELECT id, role, 1 FROM staff;

            CREATE TABLE IF NOT EXISTS login_attempts (
                staff_id     TEXT PRIMARY KEY REFERENCES staff(id),
                failures     INTEGER NOT NULL DEFAULT 0 CHECK (failures >= 0),
                locked_until INTEGER
            );

            ALTER TABLE encounter_notes ADD COLUMN author_id TEXT;
            ALTER TABLE encounter_notes ADD COLUMN author_hat TEXT;
            ALTER TABLE payments ADD COLUMN received_by_id TEXT;
            ALTER TABLE payments ADD COLUMN received_by_hat TEXT;
            ALTER TABLE dispenses ADD COLUMN given_by_id TEXT;
            ALTER TABLE dispenses ADD COLUMN given_by_hat TEXT;
            ALTER TABLE visit_lines ADD COLUMN waived_by_id TEXT;
            ALTER TABLE visit_lines ADD COLUMN waived_by_hat TEXT;
        "#,
    },
    Migration {
        version: 11,
        name: "peer_device_id",
        sql: r#"
            -- A peer is a PC identity, not an IP row. device_id lets discovery
            -- refresh a known peer's address when DHCP moves it, so pairing
            -- survives forever. Legacy rows keep NULL until rediscovered.
            ALTER TABLE sync_peers ADD COLUMN device_id TEXT;
            CREATE UNIQUE INDEX IF NOT EXISTS sync_peers_device
                ON sync_peers (device_id) WHERE device_id IS NOT NULL;
        "#,
    },
];
