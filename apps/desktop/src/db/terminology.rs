use anyhow::Result;
use rusqlite::{Connection, OpenFlags, params};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct DiagnosisHit {
    pub code: String,
    pub title: String,
    pub synonyms: String,
    pub department: Option<String>,
}

#[derive(Debug, Clone)]
pub struct OrderBundleItem {
    pub item_kind: String,
    pub catalog_ref: String,
    pub default_qty: i64,
}

#[derive(Debug, Clone)]
pub struct OrderBundle {
    pub id: String,
    pub icd10_code: String,
    pub label: String,
    pub items: Vec<OrderBundleItem>,
}

#[derive(Debug, Clone)]
pub struct LabTestHit {
    pub code: String,
    pub name: String,
    pub unit: Option<String>,
    pub ref_range: Option<String>,
    pub quick_picks: Option<String>,
    pub synonyms: String,
    pub catalog_ref: Option<String>,
}

#[derive(Debug, Clone)]
pub struct DrugHit {
    pub code: String,
    pub name: String,
    pub synonyms: String,
    pub strength: Option<String>,
    pub default_dose: Option<String>,
    pub default_freq: Option<String>,
    pub default_days: Option<i64>,
    pub catalog_ref: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AllergenHit {
    pub code: String,
    pub name: String,
    pub category: String,
    pub synonyms: String,
}

/// One drug -> its relevant allergen terms, loaded at boot so a consultation
/// never queries SQLite just to show a safety warning.
#[derive(Debug, Clone)]
struct AllergyRule {
    drug_code: String,
    drug_name: String,
    catalog_ref: Option<String>,
    terms: Vec<(String, String)>, // (canonical name, lowercase searchable text)
}

/// Read-only terminology store with a boot-time top-50 in-memory cache,
/// hot-tier FTS5 search, and optional cold-tier fallback.
pub struct TerminologyStore {
    hot_conn: Connection,
    cold_conn: Option<Connection>,
    top_50_cache: Vec<DiagnosisHit>,
    allergy_rules: Vec<AllergyRule>,
}

impl TerminologyStore {
    /// Open `terminology.db` (and optional `terminology_cold.db`) read-only,
    /// loading the top 50 clinic diagnoses into memory at boot.
    pub fn open(hot_path: &Path, cold_path: Option<&Path>) -> Result<Self> {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let hot_conn = Connection::open_with_flags(hot_path, flags)?;
        let cold_conn = match cold_path {
            Some(p) if p.exists() => Some(Connection::open_with_flags(p, flags)?),
            _ => None,
        };
        let top_50_cache = load_top_50(&hot_conn)?;
        let allergy_rules = load_allergy_rules(&hot_conn);
        Ok(Self {
            hot_conn,
            cold_conn,
            top_50_cache,
            allergy_rules,
        })
    }

    /// In-memory seeded store for development/first-run when `terminology.db`
    /// has not been provisioned on disk yet.
    pub fn open_in_memory_seeded() -> Result<Self> {
        let hot_conn = Connection::open_in_memory()?;
        hot_conn.execute_batch(include_str!("terminology_schema.sql"))?;
        let top_50_cache = load_top_50(&hot_conn)?;
        let allergy_rules = load_allergy_rules(&hot_conn);
        Ok(Self {
            hot_conn,
            cold_conn: None,
            top_50_cache,
            allergy_rules,
        })
    }

    /// Search diagnoses by clinical term/synonym.
    /// Empty query returns the in-memory top-50 cache with zero disk I/O.
    pub fn search_diagnoses(
        &self,
        query: &str,
        department: Option<&str>,
    ) -> Result<Vec<DiagnosisHit>> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            let hits = self
                .top_50_cache
                .iter()
                .filter(|d| match department {
                    Some(dept) if !dept.is_empty() => d.department.as_deref() == Some(dept),
                    _ => true,
                })
                .cloned()
                .collect();
            return Ok(hits);
        }

        let fts_query = build_fts_prefix_query(trimmed);
        let mut hits = query_fts(
            &self.hot_conn,
            "icd10_hot",
            "icd10_hot_fts",
            &fts_query,
            department,
            25,
        )?;

        if hits.len() < 5 {
            if let Some(cold) = &self.cold_conn {
                let extra = query_fts(
                    cold,
                    "icd10_cold",
                    "icd10_cold_fts",
                    &fts_query,
                    department,
                    20,
                )?;
                for item in extra {
                    if !hits.iter().any(|h| h.code == item.code) {
                        hits.push(item);
                    }
                }
            }
        }
        Ok(hits)
    }

    /// Return pre-linked order bundles for a selected ICD-10 code.
    pub fn get_bundles_for_code(&self, icd10_code: &str) -> Result<Vec<OrderBundle>> {
        let mut stmt = self
            .hot_conn
            .prepare("SELECT id, icd10_code, label FROM order_bundles WHERE icd10_code = ?1")?;
        let mut bundles: Vec<OrderBundle> = stmt
            .query_map(params![icd10_code], |row| {
                Ok(OrderBundle {
                    id: row.get(0)?,
                    icd10_code: row.get(1)?,
                    label: row.get(2)?,
                    items: Vec::new(),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let mut item_stmt = self.hot_conn.prepare(
            "SELECT item_kind, catalog_ref, default_qty FROM order_bundle_items WHERE bundle_id = ?1",
        )?;
        for bundle in &mut bundles {
            bundle.items = item_stmt
                .query_map(params![&bundle.id], |row| {
                    Ok(OrderBundleItem {
                        item_kind: row.get(0)?,
                        catalog_ref: row.get(1)?,
                        default_qty: row.get(2)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
        }
        Ok(bundles)
    }

    /// Search lab tests by name/synonym (FTS5 prefix). Empty query: top by usage_rank.
    pub fn search_lab_tests(&self, query: &str, limit: usize) -> Result<Vec<LabTestHit>> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            let mut stmt = self.hot_conn.prepare(
                "SELECT code, name, synonyms, unit, ref_range, quick_picks, catalog_ref FROM lab_tests_hot ORDER BY usage_rank ASC LIMIT ?1")?;
            return Ok(stmt
                .query_map(params![limit as i64], map_lab_hit)?
                .collect::<rusqlite::Result<Vec<_>>>()?);
        }
        let fts = build_fts_prefix_query(trimmed);
        let mut hits = query_lab_fts(
            &self.hot_conn,
            "lab_tests_hot",
            "lab_tests_hot_fts",
            &fts,
            limit,
        )?;
        if hits.len() < 5 {
            if let Some(cold) = &self.cold_conn {
                if let Ok(extra) =
                    query_lab_fts(cold, "lab_tests_cold", "lab_tests_cold_fts", &fts, 20)
                {
                    for item in extra {
                        if !hits.iter().any(|h| h.code == item.code) {
                            hits.push(item);
                        }
                    }
                }
            }
        }
        Ok(hits)
    }

    /// Search the formulary by drug name/synonym (FTS5 prefix). Empty query: top by usage_rank.
    pub fn search_drugs(&self, query: &str, limit: usize) -> Result<Vec<DrugHit>> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            let mut stmt = self.hot_conn.prepare(
                "SELECT code, name, synonyms, strength, default_dose, default_freq, default_days, catalog_ref FROM drugs_hot ORDER BY usage_rank ASC LIMIT ?1")?;
            return Ok(stmt
                .query_map(params![limit as i64], map_drug_hit)?
                .collect::<rusqlite::Result<Vec<_>>>()?);
        }
        let fts = build_fts_prefix_query(trimmed);
        let mut hits = query_drug_fts(&self.hot_conn, "drugs_hot", "drugs_hot_fts", &fts, limit)?;
        if hits.len() < 5 {
            if let Some(cold) = &self.cold_conn {
                if let Ok(extra) = query_drug_fts(cold, "drugs_cold", "drugs_cold_fts", &fts, 20) {
                    for item in extra {
                        if !hits.iter().any(|h| h.code == item.code) {
                            hits.push(item);
                        }
                    }
                }
            }
        }
        Ok(hits)
    }

    /// Look up a lab test template by LOINC code or FTS5 name/synonym match.
    pub fn find_lab_template(&self, name_or_code: &str) -> Option<LabTestHit> {
        let trimmed = name_or_code.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Ok(hit) = self.hot_conn.query_row(
            "SELECT code, name, synonyms, unit, ref_range, quick_picks, catalog_ref FROM lab_tests_hot WHERE code = ?1 LIMIT 1",
            params![trimmed], map_lab_hit) { return Some(hit); }
        let fts = build_fts_prefix_query(trimmed);
        if fts.is_empty() {
            return None;
        }
        self.hot_conn.query_row(
            "SELECT t.code, t.name, t.synonyms, t.unit, t.ref_range, t.quick_picks, t.catalog_ref FROM lab_tests_hot_fts f JOIN lab_tests_hot t ON t.rowid = f.rowid WHERE lab_tests_hot_fts MATCH ?1 ORDER BY t.usage_rank ASC LIMIT 1",
            params![fts], map_lab_hit).ok()
    }

    /// Structured allergen vocabulary for patient records. Drug classes come
    /// first so the safety-relevant entries are always visible on a blank query.
    pub fn search_allergens(&self, query: &str, limit: usize) -> Result<Vec<AllergenHit>> {
        if !table_exists(&self.hot_conn, "allergens_hot") {
            return Ok(Vec::new());
        }
        let trimmed = query.trim();
        let sql = if trimmed.is_empty() {
            "SELECT code, name, category, synonyms FROM allergens_hot \
             ORDER BY CASE category WHEN 'Drug' THEN 0 WHEN 'Food' THEN 1 ELSE 2 END, name LIMIT ?1"
                .to_owned()
        } else {
            "SELECT t.code, t.name, t.category, t.synonyms FROM allergens_hot_fts f \
             JOIN allergens_hot t ON t.rowid = f.rowid WHERE allergens_hot_fts MATCH ?1 \
             ORDER BY t.name LIMIT ?2"
                .to_owned()
        };
        let mut stmt = self.hot_conn.prepare(&sql)?;
        let rows = if trimmed.is_empty() {
            stmt.query_map(params![limit as i64], map_allergen_hit)?
                .collect::<rusqlite::Result<Vec<_>>>()?
        } else {
            stmt.query_map(
                params![build_fts_prefix_query(trimmed), limit as i64],
                map_allergen_hit,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?
        };
        Ok(rows)
    }

    /// Advisory only: returns the canonical allergen that conflicts with a
    /// drug, or None. Never blocks an order — the clinician decides.
    pub fn allergy_conflict(&self, drug_label: &str, allergies: &str) -> Option<String> {
        if allergies.trim().is_empty() || self.allergy_rules.is_empty() {
            return None;
        }
        let label = drug_label.trim().to_lowercase();
        if label.is_empty() {
            return None;
        }
        let noted = allergies.to_lowercase();
        for rule in &self.allergy_rules {
            let named = rule.drug_name.to_lowercase();
            let matched = rule.drug_code.eq_ignore_ascii_case(&label)
                || rule
                    .catalog_ref
                    .as_deref()
                    .is_some_and(|r| r.eq_ignore_ascii_case(&label))
                || named == label
                || named.contains(&label)
                || label.contains(&named);
            if !matched {
                continue;
            }
            for (name, packed) in &rule.terms {
                if packed
                    .split('|')
                    .any(|term| term.len() > 2 && noted.contains(term))
                {
                    return Some(name.clone());
                }
            }
        }
        None
    }
}

fn table_exists(conn: &Connection, table: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
        params![table],
        |_| Ok(()),
    )
    .is_ok()
}

fn map_allergen_hit(row: &rusqlite::Row<'_>) -> rusqlite::Result<AllergenHit> {
    Ok(AllergenHit {
        code: row.get(0)?,
        name: row.get(1)?,
        category: row.get(2)?,
        synonyms: row.get(3)?,
    })
}

fn load_allergy_rules(conn: &Connection) -> Vec<AllergyRule> {
    if !table_exists(conn, "allergen_crosswalk") {
        return Vec::new();
    }
    let sql = "SELECT d.code, d.name, d.catalog_ref, a.name, a.synonyms \
               FROM allergen_crosswalk x \
               JOIN drugs_hot d ON d.code = x.drug_code \
               JOIN allergens_hot a ON a.code = x.allergen_code";
    let mut stmt = match conn.prepare(sql) {
        Ok(stmt) => stmt,
        Err(_) => return Vec::new(),
    };
    let rows = match stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
        ))
    }) {
        Ok(rows) => rows,
        Err(_) => return Vec::new(),
    };
    let mut rules: Vec<AllergyRule> = Vec::new();
    for row in rows.flatten() {
        let (code, name, catalog_ref, allergen, synonyms) = row;
        let mut terms: Vec<String> = std::iter::once(allergen.to_lowercase())
            .chain(
                synonyms
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_lowercase),
            )
            .collect();
        terms.sort();
        terms.dedup();
        if let Some(rule) = rules.iter_mut().find(|r| r.drug_code == code) {
            rule.terms.push((allergen, terms.join("|")));
        } else {
            rules.push(AllergyRule {
                drug_code: code,
                drug_name: name,
                catalog_ref,
                terms: vec![(allergen, terms.join("|"))],
            });
        }
    }
    rules
}

fn load_top_50(conn: &Connection) -> Result<Vec<DiagnosisHit>> {
    let mut stmt = conn.prepare(
        "SELECT code, title, synonyms, department
           FROM icd10_hot
          WHERE is_active = 1
          ORDER BY usage_rank ASC, title ASC
          LIMIT 50",
    )?;
    let rows = stmt
        .query_map([], |row| {
            Ok(DiagnosisHit {
                code: row.get(0)?,
                title: row.get(1)?,
                synonyms: row.get(2)?,
                department: row.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

fn query_fts(
    conn: &Connection,
    table: &str,
    fts_table: &str,
    fts_query: &str,
    department: Option<&str>,
    limit: usize,
) -> Result<Vec<DiagnosisHit>> {
    let sql = match department {
        Some(dept) if !dept.is_empty() => format!(
            "SELECT t.code, t.title, t.synonyms, t.department
               FROM {fts_table} f
               JOIN {table} t ON t.rowid = f.rowid
              WHERE {fts_table} MATCH ?1 AND t.is_active = 1 AND t.department = ?2
              ORDER BY t.usage_rank ASC
              LIMIT ?3"
        ),
        _ => format!(
            "SELECT t.code, t.title, t.synonyms, t.department
               FROM {fts_table} f
               JOIN {table} t ON t.rowid = f.rowid
              WHERE {fts_table} MATCH ?1 AND t.is_active = 1
              ORDER BY t.usage_rank ASC
              LIMIT ?2"
        ),
    };

    let mut stmt = conn.prepare(&sql)?;
    let rows = match department {
        Some(dept) if !dept.is_empty() => stmt
            .query_map(params![fts_query, dept, limit as i64], map_hit)?
            .collect::<rusqlite::Result<Vec<_>>>()?,
        _ => stmt
            .query_map(params![fts_query, limit as i64], map_hit)?
            .collect::<rusqlite::Result<Vec<_>>>()?,
    };
    Ok(rows)
}

fn map_hit(row: &rusqlite::Row<'_>) -> rusqlite::Result<DiagnosisHit> {
    Ok(DiagnosisHit {
        code: row.get(0)?,
        title: row.get(1)?,
        synonyms: row.get(2)?,
        department: row.get(3)?,
    })
}

fn map_lab_hit(row: &rusqlite::Row<'_>) -> rusqlite::Result<LabTestHit> {
    Ok(LabTestHit {
        code: row.get(0)?,
        name: row.get(1)?,
        synonyms: row.get(2)?,
        unit: row.get(3)?,
        ref_range: row.get(4)?,
        quick_picks: row.get(5)?,
        catalog_ref: row.get(6)?,
    })
}

fn query_lab_fts(
    conn: &Connection,
    table: &str,
    fts_table: &str,
    fts_query: &str,
    limit: usize,
) -> Result<Vec<LabTestHit>> {
    let sql = format!(
        "SELECT t.code, t.name, t.synonyms, t.unit, t.ref_range, t.quick_picks, t.catalog_ref FROM {fts_table} f JOIN {table} t ON t.rowid = f.rowid WHERE {fts_table} MATCH ?1 ORDER BY t.usage_rank ASC LIMIT ?2"
    );
    let mut stmt = conn.prepare(&sql)?;
    Ok(stmt
        .query_map(params![fts_query, limit as i64], map_lab_hit)?
        .collect::<rusqlite::Result<Vec<_>>>()?)
}

fn map_drug_hit(row: &rusqlite::Row<'_>) -> rusqlite::Result<DrugHit> {
    Ok(DrugHit {
        code: row.get(0)?,
        name: row.get(1)?,
        synonyms: row.get(2)?,
        strength: row.get(3)?,
        default_dose: row.get(4)?,
        default_freq: row.get(5)?,
        default_days: row.get(6)?,
        catalog_ref: row.get(7)?,
    })
}

fn query_drug_fts(
    conn: &Connection,
    table: &str,
    fts_table: &str,
    fts_query: &str,
    limit: usize,
) -> Result<Vec<DrugHit>> {
    let sql = format!(
        "SELECT t.code, t.name, t.synonyms, t.strength, t.default_dose, t.default_freq, t.default_days, t.catalog_ref FROM {fts_table} f JOIN {table} t ON t.rowid = f.rowid WHERE {fts_table} MATCH ?1 ORDER BY t.usage_rank ASC LIMIT ?2"
    );
    let mut stmt = conn.prepare(&sql)?;
    Ok(stmt
        .query_map(params![fts_query, limit as i64], map_drug_hit)?
        .collect::<rusqlite::Result<Vec<_>>>()?)
}

fn build_fts_prefix_query(input: &str) -> String {
    input
        .split_whitespace()
        .filter_map(|tok| {
            let clean: String = tok.chars().filter(|c| c.is_alphanumeric()).collect();
            if clean.is_empty() {
                None
            } else {
                Some(format!("{clean}*"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lab_and_drug_search_respect_limit_and_synonyms() {
        let store = TerminologyStore::open_in_memory_seeded().expect("seeded");
        assert_eq!(store.search_lab_tests("", 2).expect("labs").len(), 2);
        assert_eq!(store.search_drugs("", 3).expect("drugs").len(), 3);
        let hits = store.search_drugs("panadol", 25).expect("search");
        assert!(hits.iter().any(|h| h.name == "Paracetamol"));
        let hits = store.search_lab_tests("cbc", 25).expect("search");
        assert!(hits.iter().any(|h| h.code == "58410-2"));
    }

    #[test]
    fn allergen_search_and_drug_conflict_are_built_in() {
        let store = TerminologyStore::open_in_memory_seeded().expect("seeded");
        let hits = store.search_allergens("penicillin", 10).expect("allergens");
        assert!(hits.iter().any(|h| h.code == "ALG-PEN"));
        assert!(
            store
                .search_allergens("", 5)
                .expect("top allergens")
                .iter()
                .all(|h| h.category == "Drug")
        );
        assert_eq!(
            store.allergy_conflict("DRG-AMX", "Penicillins, Peanuts"),
            Some("Penicillins".to_owned())
        );
        assert_eq!(store.allergy_conflict("DRG-PAR", "Penicillins"), None);
        assert_eq!(store.allergy_conflict("DRG-AMX", ""), None);
    }
}
