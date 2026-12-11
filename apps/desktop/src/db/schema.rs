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
];
