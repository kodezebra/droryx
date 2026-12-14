//! The local change feed, the peer list and the merge rules.
//!
//! Every replicated table has a `sync_seq` column. Migration 9 added triggers
//! that move one shared counter forward on every write and stamp the row with
//! this install's origin and Lamport value. That is why the scattered write
//! paths in `db` and `state` need no changes: the database remembers for them.
//!
//! Pulls are idempotent by row id. Append-only ledgers are inserted and ignored
//! on replay; mutable rows are replaced only when the incoming `(lamport,
//! origin)` is newer. A receiver always assigns its own `sync_seq`, so a row
//! relayed through a third PC can be pulled again without confusion.

use std::collections::HashSet;

use anyhow::{Result, bail};
use rusqlite::{Connection, params, types::Value as Sql};
use serde_json::Value as Json;

use crate::sync::protocol::ChangeRow;

/// Tables that cross the wire. `staff` and the draft/temporary projections do
/// not: login policy is local, and invoices are rebuilt from visit lines.
pub const SYNC_TABLES: &[&str] = &[
    "patients",
    "visits",
    "visit_lines",
    "payments",
    "payment_lines",
    "encounter_notes",
    "vitals",
    "orders",
    "results",
    "encounters",
    "observations",
    "conditions",
    "service_requests",
    "medication_requests",
    "visit_diagnoses",
    "dispenses",
    "services",
];

/// Never edited, so a replayed row is simply ignored.
const APPEND_ONLY: &[&str] = &[
    "payments",
    "payment_lines",
    "encounter_notes",
    "vitals",
    "results",
    "visit_diagnoses",
    "dispenses",
    "observations",
    "conditions",
];

const METADATA: [&str; 4] = ["sync_seq", "origin", "lamport", "deleted_at"];

#[derive(Clone, Debug)]
pub struct SyncPeer {
    pub id: String,
    /// The remote install's stable id (migration 11). `None` for legacy rows
    /// paired before peers carried an identity; discovery fills it on sight.
    pub device_id: Option<String>,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub token: String,
    pub last_pulled_seq: i64,
    pub last_seen_at: Option<String>,
    pub last_error: Option<String>,
}

impl SyncPeer {
    pub fn display_name(&self) -> String {
        if self.name.trim().is_empty() {
            format!("{}:{}", self.host, self.port)
        } else {
            self.name.clone()
        }
    }
}

pub struct PullPage {
    pub rows: Vec<ChangeRow>,
    pub next_seq: i64,
    pub has_more: bool,
}

pub fn meta(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
        .ok()
}

pub fn set_meta(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

/// The origin written onto local rows. Migration 9 seeds a random id; this is
/// only the repair path for a database that predates that seed.
pub fn ensure_device_id(conn: &Connection) -> Result<String> {
    if let Some(id) = meta(conn, "device_id").filter(|id| !id.is_empty()) {
        return Ok(id);
    }
    let id = super::new_id();
    set_meta(conn, "device_id", &id)?;
    Ok(id)
}

pub fn sync_peers(conn: &Connection) -> Result<Vec<SyncPeer>> {
    let mut stmt = conn.prepare(
        "SELECT id, device_id, name, host, port, token, last_pulled_seq,
                last_seen_at, last_error
           FROM sync_peers ORDER BY rowid",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(SyncPeer {
            id: r.get(0)?,
            device_id: r.get(1)?,
            name: r.get(2)?,
            host: r.get(3)?,
            port: r.get::<_, i64>(4)? as u16,
            token: r.get(5)?,
            last_pulled_seq: r.get(6)?,
            last_seen_at: r.get(7)?,
            last_error: r.get(8)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

#[allow(dead_code)]
pub fn add_sync_peer(
    conn: &Connection,
    name: &str,
    host: &str,
    port: u16,
    token: &str,
) -> Result<()> {
    add_or_update_peer(conn, None, name, host, port, token).map(|_| ())
}

/// Insert a peer, or refresh the existing row for the same PC. Identity is
/// the remote `device_id` when known, else host+port; either way a re-pair
/// or a rediscovery updates the row instead of duplicating it.
pub fn add_or_update_peer(
    conn: &Connection,
    device_id: Option<&str>,
    name: &str,
    host: &str,
    port: u16,
    token: &str,
) -> Result<String> {
    let token = lan_http::pairing::normalize(token)
        .ok_or_else(|| anyhow::anyhow!("that pairing code is not valid"))?;
    let host = host.trim();
    if host.is_empty() || port == 0 {
        bail!("a peer needs an address and a port");
    }
    let device_id = device_id.map(str::trim).filter(|id| !id.is_empty());
    let existing: Option<String> = match device_id {
        Some(id) => conn
            .query_row(
                "SELECT id FROM sync_peers WHERE device_id = ?1",
                [id],
                |r| r.get(0),
            )
            .ok(),
        None => conn
            .query_row(
                "SELECT id FROM sync_peers WHERE host = ?1 AND port = ?2",
                params![host, port as i64],
                |r| r.get(0),
            )
            .ok(),
    };
    if let Some(id) = existing {
        conn.execute(
            "UPDATE sync_peers SET device_id = COALESCE(?2, device_id),
                    name = ?3, host = ?4, port = ?5, token = ?6, last_error = NULL
             WHERE id = ?1",
            params![id, device_id, name.trim(), host, port as i64, token],
        )?;
        return Ok(id);
    }
    let id = super::new_id();
    conn.execute(
        "INSERT INTO sync_peers (id, device_id, name, host, port, token)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, device_id, name.trim(), host, port as i64, token],
    )?;
    Ok(id)
}

/// Refresh a known peer's address from discovery. Returns `true` when the
/// stored endpoint actually changed (the caller then syncs right away).
pub fn update_peer_endpoint(
    conn: &Connection,
    device_id: &str,
    name: &str,
    host: &str,
    port: u16,
) -> bool {
    // Adopt the identity onto a legacy row that matches by endpoint, else
    // match by identity outright.
    let updated = conn
        .execute(
            "UPDATE sync_peers SET device_id = ?1, name = ?4, host = ?2, port = ?3
             WHERE device_id = ?1
                OR (device_id IS NULL AND host = ?2 AND port = ?3)",
            params![device_id, host.trim(), port as i64, name.trim()],
        )
        .unwrap_or(0);
    updated > 0
}

pub fn remove_sync_peer(conn: &Connection, id: &str) -> Result<()> {
    conn.execute("DELETE FROM sync_peers WHERE id = ?1", [id])?;
    Ok(())
}

pub fn save_sync_cursor(conn: &Connection, id: &str, seq: i64, error: Option<&str>) -> Result<()> {
    // A failed check is not a successful check-in. Keep the last good time
    // so the UI can tell "connected" from "tried and failed".
    conn.execute(
        "UPDATE sync_peers
            SET last_pulled_seq = ?2,
                last_seen_at = CASE WHEN ?3 IS NULL THEN datetime('now') ELSE last_seen_at END,
                last_error = ?3
          WHERE id = ?1",
        params![id, seq, error],
    )?;
    Ok(())
}

/// One page of the local feed, ordered by cursor rather than by wall time.
pub fn pull_page(conn: &Connection, since: i64, limit: usize) -> Result<PullPage> {
    let mut rows = Vec::new();
    for table in SYNC_TABLES {
        let sql = format!("SELECT * FROM {table} WHERE sync_seq > ?1 ORDER BY sync_seq LIMIT ?2");
        let mut stmt = conn.prepare(&sql)?;
        let names: Vec<String> = stmt.column_names().into_iter().map(str::to_owned).collect();
        let (seq_i, origin_i, lamport_i, deleted_i) = (
            index_of(&names, "sync_seq")?,
            index_of(&names, "origin")?,
            index_of(&names, "lamport")?,
            index_of(&names, "deleted_at")?,
        );
        let mut found = stmt.query(params![since, limit as i64 + 1])?;
        while let Some(r) = found.next()? {
            let mut columns = serde_json::Map::new();
            for (index, name) in names.iter().enumerate() {
                if !METADATA.contains(&name.as_str()) {
                    columns.insert(name.clone(), to_json(r.get::<_, Sql>(index)?)?);
                }
            }
            rows.push(ChangeRow {
                table: (*table).to_owned(),
                columns,
                origin: r.get(origin_i)?,
                lamport: r.get(lamport_i)?,
                deleted_at: r.get(deleted_i)?,
                seq: r.get(seq_i)?,
            });
        }
    }

    rows.sort_by_key(|row| row.seq);
    let has_more = rows.len() > limit;
    rows.truncate(limit);
    let next_seq = rows.last().map_or(since, |row| row.seq);
    Ok(PullPage {
        rows,
        next_seq,
        has_more,
    })
}

fn index_of(names: &[String], name: &str) -> Result<usize> {
    names
        .iter()
        .position(|n| n == name)
        .ok_or_else(|| anyhow::anyhow!("missing sync column {name}"))
}

fn to_json(value: Sql) -> Result<Json> {
    match value {
        Sql::Null => Ok(Json::Null),
        Sql::Integer(number) => Ok(Json::from(number)),
        Sql::Real(number) => serde_json::Number::from_f64(number)
            .map(Json::Number)
            .ok_or_else(|| anyhow::anyhow!("a non-finite number cannot cross the wire")),
        Sql::Text(text) => Ok(Json::String(text)),
        Sql::Blob(_) => bail!("a blob column cannot cross the wire"),
    }
}

fn from_json(value: &Json) -> Result<Sql> {
    match value {
        Json::Null => Ok(Sql::Null),
        Json::Bool(flag) => Ok(Sql::Integer(i64::from(*flag))),
        Json::Number(number) => number
            .as_i64()
            .map(Sql::Integer)
            .or_else(|| number.as_f64().map(Sql::Real))
            .ok_or_else(|| anyhow::anyhow!("a number cannot be read")),
        Json::String(text) => Ok(Sql::Text(text.clone())),
        _ => bail!("only scalar columns can cross the wire"),
    }
}

/// Apply one page in one transaction. Per page rather than per row: a cursor
/// saved after a page is safe because replaying it inserts or ignores by id.
pub fn apply_rows(conn: &Connection, rows: &[ChangeRow]) -> Result<usize> {
    super::tx(conn, |conn| {
        let mut applied = 0;
        for row in rows {
            if !SYNC_TABLES.contains(&row.table.as_str()) {
                bail!("a peer offered rows from unknown table {}", row.table);
            }
            if !row.columns.contains_key("id")
                || !matches!(row.columns.get("id"), Some(Json::String(id)) if !id.is_empty())
            {
                bail!("a peer offered a row without an id");
            }
            let known = table_columns(conn, &row.table)?;
            let mut keys: Vec<&String> = row.columns.keys().collect();
            keys.sort();
            for key in &keys {
                if !known.contains(key.as_str()) || METADATA.contains(&key.as_str()) {
                    bail!("a peer offered an unknown column {}", key);
                }
            }

            // Keep this install's Lamport clock at least as high as anything
            // seen. The trigger adds one locally before stamping the row.
            let current = meta(conn, "sync_seq")
                .and_then(|value| value.parse::<i64>().ok())
                .unwrap_or(0);
            set_meta(conn, "sync_seq", &current.max(row.lamport).to_string())?;

            let mut values: Vec<Sql> = keys
                .iter()
                .map(|key| from_json(&row.columns[*key]))
                .collect::<Result<_>>()?;
            values.push(Sql::Text(row.origin.clone()));
            values.push(Sql::Integer(row.lamport));
            values.push(
                row.deleted_at
                    .as_deref()
                    .map_or(Sql::Null, |date| Sql::Text(date.to_owned())),
            );

            let mut names: Vec<String> = keys.iter().map(|key| quote(key)).collect();
            names.push("origin".to_owned());
            names.push("lamport".to_owned());
            names.push("deleted_at".to_owned());
            let placeholders = vec!["?"; names.len()].join(", ");
            let table = quote(&row.table);

            if APPEND_ONLY.contains(&row.table.as_str()) {
                let sql = format!(
                    "INSERT OR IGNORE INTO {table} ({}) VALUES ({placeholders})",
                    names.join(", ")
                );
                conn.execute(&sql, rusqlite::params_from_iter(values.iter()))?;
            } else {
                let assignments: Vec<String> = names
                    .iter()
                    .filter(|name| *name != "\"id\"")
                    .map(|name| format!("{name} = excluded.{name}"))
                    .collect();
                let sql = format!(
                    "INSERT INTO {table} ({}) VALUES ({placeholders}) \
                     ON CONFLICT(id) DO UPDATE SET {} \
                     WHERE (lamport, origin) < (excluded.lamport, excluded.origin)",
                    names.join(", "),
                    assignments.join(", ")
                );
                conn.execute(&sql, rusqlite::params_from_iter(values.iter()))?;
            }
            applied += 1;
        }
        Ok(applied)
    })
}

fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn table_columns(conn: &Connection, table: &str) -> Result<HashSet<String>> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(1))?;
    Ok(rows.collect::<rusqlite::Result<HashSet<_>>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{MIGRATIONS, create_patient, create_visit};
    use storage::Store;

    fn store() -> Store {
        let mut store = Store::open_in_memory().expect("in memory");
        store.migrate(MIGRATIONS).expect("migrations");
        store
    }

    #[test]
    fn local_writes_are_stamped_and_backfilled_rows_get_an_origin() {
        let store = store();
        let conn = store.conn();
        let patient = create_patient(conn, "Anna", "071", Some(30), "F", "").expect("patient");
        let row = conn
            .query_row(
                "SELECT origin, lamport, sync_seq FROM patients WHERE id = ?1",
                [&patient.id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                },
            )
            .expect("stamped row");
        assert_ne!(row.0, "local");
        assert!(row.1 > 0);
        assert!(row.2 > 0);
        // Seeded services predate the trigger and were backfilled by migration 9.
        let seeded: (String, i64, i64) = conn
            .query_row(
                "SELECT origin, lamport, sync_seq FROM services WHERE id = 'svc-consult'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .expect("seeded service");
        assert_ne!(seeded.0, "local");
        let _ = conn;
    }

    #[test]
    fn a_page_travels_to_a_second_store_and_replay_is_idempotent() {
        let a = store();
        let b = store();
        let visit = create_visit(
            a.conn(),
            &create_patient(a.conn(), "Anna", "071", None, "", "")
                .expect("patient")
                .id,
            "doctor",
            "Mary",
        )
        .expect("visit");

        let page = pull_page(a.conn(), 0, 100).expect("pull");
        assert!(!page.rows.is_empty());
        apply_rows(b.conn(), &page.rows).expect("apply");
        let first: i64 = b
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM patients WHERE full_name = 'Anna'",
                [],
                |r| r.get(0),
            )
            .expect("count");
        apply_rows(b.conn(), &page.rows).expect("replay");
        let second: i64 = b
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM patients WHERE full_name = 'Anna'",
                [],
                |r| r.get(0),
            )
            .expect("count");
        assert_eq!(first, 1);
        assert_eq!(second, 1, "replaying a page must not duplicate rows");
        let _ = visit;
    }

    #[test]
    fn a_failed_check_does_not_erase_the_last_good_check() {
        let store = store();
        let conn = store.conn();
        let id = add_or_update_peer(
            conn,
            Some("device-b"),
            "Back office",
            "192.168.1.20",
            47_832,
            &lan_http::pairing::generate(),
        )
        .expect("peer");
        save_sync_cursor(conn, &id, 5, None).expect("good check");
        let good = sync_peers(conn)
            .expect("peers")
            .into_iter()
            .next()
            .expect("peer")
            .last_seen_at;
        assert!(good.is_some());
        save_sync_cursor(conn, &id, 5, Some("Not reachable")).expect("bad check");
        let peer = sync_peers(conn)
            .expect("peers")
            .into_iter()
            .next()
            .expect("peer");
        assert_eq!(peer.last_seen_at, good);
        assert_eq!(peer.last_error.as_deref(), Some("Not reachable"));
    }

    #[test]
    fn re_pairing_refreshes_one_row_and_discovery_moves_it() {
        let store = store();
        let conn = store.conn();
        let token = lan_http::pairing::generate();
        let first = add_or_update_peer(
            conn,
            Some("device-b"),
            "Back",
            "192.168.1.20",
            47_832,
            &token,
        )
        .expect("first pair");
        let second = add_or_update_peer(
            conn,
            Some("device-b"),
            "Back office",
            "192.168.1.20",
            47_832,
            &token,
        )
        .expect("re-pair");
        assert_eq!(first, second, "same device_id must refresh, not duplicate");
        assert_eq!(sync_peers(conn).expect("peers").len(), 1);

        assert!(update_peer_endpoint(
            conn,
            "device-b",
            "Back office",
            "192.168.1.44",
            47_832
        ));
        let peers = sync_peers(conn).expect("peers");
        assert_eq!(
            peers[0].host, "192.168.1.44",
            "DHCP move follows the identity"
        );
        assert_eq!(peers[0].name, "Back office");
    }

    #[test]
    fn a_newer_row_wins_a_whole_row_merge() {
        let a = store();
        let b = store();
        let patient = create_patient(a.conn(), "Anna", "071", None, "", "").expect("patient");
        let page = pull_page(a.conn(), 0, 100).expect("pull");
        apply_rows(b.conn(), &page.rows).expect("apply");

        b.conn()
            .execute(
                "UPDATE patients SET full_name = 'Anna B' WHERE id = ?1",
                [&patient.id],
            )
            .expect("local edit on B");
        let page = pull_page(b.conn(), 0, 100).expect("B pull");
        apply_rows(a.conn(), &page.rows).expect("A applies B's edit");
        let name: String = a
            .conn()
            .query_row(
                "SELECT full_name FROM patients WHERE id = ?1",
                [&patient.id],
                |r| r.get(0),
            )
            .expect("name");
        assert_eq!(name, "Anna B");
    }
}
