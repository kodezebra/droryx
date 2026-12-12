-- Read-only hot-tier terminology database schema (terminology.db)
-- Separate from clinic.db; opened with SQLITE_OPEN_READ_ONLY at runtime.

CREATE TABLE IF NOT EXISTS icd10_hot (
    code        TEXT PRIMARY KEY,
    title       TEXT NOT NULL,
    synonyms    TEXT NOT NULL DEFAULT '',
    department  TEXT,
    usage_rank  INTEGER NOT NULL DEFAULT 1000,
    is_active   INTEGER NOT NULL DEFAULT 1
);

CREATE VIRTUAL TABLE IF NOT EXISTS icd10_hot_fts USING fts5(
    title,
    synonyms,
    content='icd10_hot',
    content_rowid='rowid',
    detail=column,
    columnsize=0
);

CREATE TABLE IF NOT EXISTS order_bundles (
    id          TEXT PRIMARY KEY,
    icd10_code  TEXT NOT NULL,
    label       TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS order_bundle_items (
    bundle_id   TEXT NOT NULL,
    item_kind   TEXT NOT NULL, -- 'lab' | 'med' | 'service'
    catalog_ref TEXT NOT NULL,
    default_qty INTEGER NOT NULL DEFAULT 1
);

CREATE INDEX IF NOT EXISTS idx_order_bundles_code ON order_bundles(icd10_code);
CREATE INDEX IF NOT EXISTS idx_order_bundle_items_bundle ON order_bundle_items(bundle_id);

-- Seed: real WHO ICD-10 codes for common outpatient presentations
-- [PLACEHOLDER: import full ~1,500 curated clinic diagnoses + local synonyms]
INSERT OR IGNORE INTO icd10_hot (code, title, synonyms, department, usage_rank) VALUES
    ('J06.9', 'Acute upper respiratory infection, unspecified', 'URTI, common cold, sore throat, flu-like', 'General', 1),
    ('I10',   'Essential (primary) hypertension', 'high blood pressure, HTN, elevated BP', 'Cardiology', 2),
    ('E11.9', 'Type 2 diabetes mellitus without complications', 'T2DM, diabetes, high blood sugar', 'Endocrinology', 3),
    ('A09',   'Infectious gastroenteritis and colitis, unspecified', 'diarrhea, gastroenteritis, stomach flu, vomiting', 'General', 4),
    ('J18.9', 'Pneumonia, unspecified organism', 'chest infection, pneumonia, lower respiratory infection', 'General', 5),
    ('N39.0', 'Urinary tract infection, site not specified', 'UTI, dysuria, painful urination, cystitis', 'General', 6),
    ('R51',   'Headache', 'headache, cephalalgia, migraine-like', 'Neurology', 7),
    ('M54.5', 'Low back pain', 'backache, lumbago, lower back pain', 'Orthopedics', 8),
    ('K29.7', 'Gastritis, unspecified', 'stomach pain, dyspepsia, acid reflux, gastritis', 'General', 9),
    ('L30.9', 'Dermatitis, unspecified', 'rash, eczema, skin irritation', 'Dermatology', 10),
    ('B54',   'Unspecified malaria', 'malaria, fever, chills, plasmodium', 'General', 11),
    ('A01.0', 'Typhoid fever', 'typhoid, enteric fever, salmonella', 'General', 12),
    ('J45.9', 'Asthma, unspecified', 'asthma, wheezing, bronchospasm, shortness of breath', 'General', 13),
    ('D64.9', 'Anaemia, unspecified', 'anemia, anaemia, low hemoglobin, pallor', 'General', 14);

INSERT INTO icd10_hot_fts(icd10_hot_fts) VALUES('rebuild');

-- Read-only hot-tier lab tests (real LOINC codes + clinic templates)
CREATE TABLE IF NOT EXISTS lab_tests_hot (
    code        TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    synonyms    TEXT NOT NULL DEFAULT '',
    category    TEXT,
    unit        TEXT,
    ref_range   TEXT,
    quick_picks TEXT,
    usage_rank  INTEGER NOT NULL DEFAULT 1000,
    catalog_ref TEXT        -- maps to a local Service.id for ordering
);

CREATE VIRTUAL TABLE IF NOT EXISTS lab_tests_hot_fts USING fts5(
    name,
    synonyms,
    content='lab_tests_hot',
    content_rowid='rowid',
    detail=column,
    columnsize=0
);

INSERT OR IGNORE INTO lab_tests_hot (code, name, synonyms, category, unit, ref_range, quick_picks, usage_rank, catalog_ref) VALUES
    ('58410-2', 'Complete Blood Count (CBC)', 'CBC, FBC, blood count, Hb, platelets', 'Hematology', 'g/dL', '12.0-16.0', NULL, 1, 'svc-cbc'),
    ('32700-7', 'Malaria Smear', 'malaria, thick film, thin film, RDT', 'Microbiology', NULL, 'Negative', 'Negative,Positive', 2, 'svc-malaria'),
    ('24356-8', 'Urinalysis (UA)', 'UA, urine routine, dipstick, UTI', 'Chemistry', NULL, 'Normal', 'Normal,Abnormal', 3, NULL),
    ('2345-7',  'Blood Glucose (Random)', 'RBS, blood sugar, glucose', 'Chemistry', 'mg/dL', '70-140', NULL, 4, NULL),
    ('1920-8',  'Liver Function (AST)', 'AST, SGOT, LFT', 'Chemistry', 'U/L', '10-40', NULL, 5, NULL);

INSERT INTO lab_tests_hot_fts(lab_tests_hot_fts) VALUES('rebuild');

-- Read-only formulary (drugs_hot): synonyms + editable dose defaults, mapped to local services
CREATE TABLE IF NOT EXISTS drugs_hot (
    code         TEXT PRIMARY KEY,
    name         TEXT NOT NULL,
    synonyms     TEXT NOT NULL DEFAULT '',
    strength     TEXT,
    default_dose TEXT,
    default_freq TEXT,
    default_days INTEGER,
    catalog_ref  TEXT,
    usage_rank   INTEGER NOT NULL DEFAULT 1000
);

CREATE VIRTUAL TABLE IF NOT EXISTS drugs_hot_fts USING fts5(
    name, synonyms, content='drugs_hot', content_rowid='rowid', detail=column, columnsize=0
);

INSERT OR IGNORE INTO drugs_hot (code, name, synonyms, strength, default_dose, default_freq, default_days, catalog_ref, usage_rank) VALUES
    ('DRG-ART', 'Artemether', 'coartem, artemether-lumefantrine, malaria medicine', '20mg/120mg', '1 tab', 'BD', 3, 'svc-artemether', 1),
    ('DRG-PAR', 'Paracetamol', 'panadol, acetaminophen, fever, pain', '500mg', '1 tab', 'TDS', 3, NULL, 2),
    ('DRG-AMX', 'Amoxicillin', 'amoxil, antibiotic', '500mg', '1 cap', 'TDS', 5, NULL, 3),
    ('DRG-IBU', 'Ibuprofen', 'brufen, pain, inflammation', '400mg', '1 tab', 'TDS', 3, NULL, 4),
    ('DRG-MET', 'Metformin', 'glucophage, diabetes', '500mg', '1 tab', 'BD', 30, NULL, 5),
    ('DRG-ORS', 'Oral Rehydration Salts', 'ors, rehydration, diarrhea', 'sachet', '1 sachet', 'BD', 2, NULL, 6);

INSERT INTO drugs_hot_fts(drugs_hot_fts) VALUES('rebuild');

-- Example pre-linked order bundles
-- [PLACEHOLDER: replace catalog_ref with clinic-specific catalog IDs]
INSERT OR IGNORE INTO order_bundles (id, icd10_code, label) VALUES
    ('bnd-urti', 'J06.9', 'URTI — Standard Outpatient Workup'),
    ('bnd-uti',  'N39.0', 'UTI — Urinalysis & Empiric Treatment');

INSERT OR IGNORE INTO order_bundle_items (bundle_id, item_kind, catalog_ref, default_qty) VALUES
    ('bnd-urti', 'service', 'CON-GEN', 1),
    ('bnd-uti',  'lab',     'LAB-UA',  1),
    ('bnd-uti',  'service', 'CON-GEN', 1);
