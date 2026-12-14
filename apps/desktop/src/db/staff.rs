//! Staff rows: who can sign in, which hats they hold, and the attempt log
//! that rate-limits a guessed PIN. Ported from POS `db/staff.rs`; the only
//! structural difference is hats — POS keeps one role per user, Clinic keeps
//! `staff.role` as the primary hat and `staff_hats` as the full set.

use super::*;
use anyhow::Result;
use rusqlite::Connection;

/// Every account, owner first, then the rest by name, primary hat first
/// inside each person's hat list.
///
/// Switched-off accounts are included: Settings has to list them to switch
/// them back on, and the lock screen filters them out itself.
pub fn users(conn: &Connection) -> Vec<User> {
    let mut statement = match conn.prepare(
        "SELECT s.id, s.name, s.role, s.credential, s.kind, s.active
         FROM staff s
         ORDER BY CASE s.role WHEN 'owner' THEN 0 ELSE 1 END,
                  s.name COLLATE NOCASE",
    ) {
        Ok(statement) => statement,
        Err(err) => {
            eprintln!("users prepare failed: {err}");
            return Vec::new();
        }
    };

    let rows = statement.query_map([], |row| {
        let role: String = row.get(2)?;
        let kind: String = row.get(4)?;
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            role,
            row.get::<_, Option<String>>(3)?,
            kind,
            row.get::<_, bool>(5)?,
        ))
    });

    let Ok(rows) = rows else {
        eprintln!("users query failed");
        return Vec::new();
    };

    rows.filter_map(Result::ok)
        .filter_map(|(id, name, role, credential, kind, active)| {
            Some(User {
                role: crate::state::Role::from_key(&role)?,
                hats: hats(conn, &id),
                id,
                name,
                credential,
                kind: crate::auth::CredentialKind::from_key(&kind)?,
                active,
            })
        })
        .collect()
}

/// Every hat a person holds, primary first (POS has no equivalent: one role).
pub fn hats(conn: &Connection, staff_id: &str) -> Vec<crate::state::Role> {
    let Ok(mut statement) = conn
        .prepare("SELECT role FROM staff_hats WHERE staff_id = ?1 ORDER BY is_primary DESC, role")
    else {
        return Vec::new();
    };
    let Ok(rows) = statement.query_map([staff_id], |row| row.get::<_, String>(0)) else {
        return Vec::new();
    };
    rows.filter_map(Result::ok)
        .filter_map(|key| crate::state::Role::from_key(&key))
        .collect()
}

/// The owner account, which exists once the clinic has been set up.
pub fn owner(conn: &Connection) -> Option<User> {
    users(conn)
        .into_iter()
        .find(|user| user.role == crate::state::Role::Owner)
}

/// Add an account and return it, id included. `primary` must be in `hats`.
pub fn insert_user(
    conn: &Connection,
    name: &str,
    hats: &[crate::state::Role],
    primary: crate::state::Role,
    kind: crate::auth::CredentialKind,
    credential: &str,
) -> Result<User> {
    anyhow::ensure!(!hats.is_empty(), "a person needs at least one hat");
    anyhow::ensure!(hats.contains(&primary), "the primary hat must be held");
    let id = new_id();
    tx(conn, |conn| {
        conn.execute(
            "INSERT INTO staff (id, name, role, credential, kind) VALUES (?1, ?2, ?3, ?4, ?5)",
            (id.as_str(), name, primary.key(), credential, kind.key()),
        )?;
        for hat in hats {
            conn.execute(
                "INSERT INTO staff_hats (staff_id, role, is_primary) VALUES (?1, ?2, ?3)",
                (id.as_str(), hat.key(), i64::from(*hat == primary)),
            )?;
        }
        Ok(())
    })?;

    Ok(User {
        id,
        name: name.to_owned(),
        role: primary,
        hats: hats.to_vec(),
        credential: Some(credential.to_owned()),
        kind,
        active: true,
    })
}

/// Replace which hats a person holds and which one opens at sign-in.
/// The owner account keeps its single Owner hat; the caller enforces that.
pub fn set_user_hats(
    conn: &Connection,
    id: &str,
    hats: &[crate::state::Role],
    primary: crate::state::Role,
) -> Result<()> {
    anyhow::ensure!(!hats.is_empty(), "a person needs at least one hat");
    anyhow::ensure!(hats.contains(&primary), "the primary hat must be held");
    tx(conn, |conn| {
        conn.execute("DELETE FROM staff_hats WHERE staff_id = ?1", [id])?;
        for hat in hats {
            conn.execute(
                "INSERT INTO staff_hats (staff_id, role, is_primary) VALUES (?1, ?2, ?3)",
                (id, hat.key(), i64::from(*hat == primary)),
            )?;
        }
        let changed = conn.execute(
            "UPDATE staff SET role = ?2 WHERE id = ?1",
            (id, primary.key()),
        )?;
        anyhow::ensure!(changed == 1, "that account no longer exists");
        Ok(())
    })
}

/// Switch an account on or off. Accounts are never deleted: the clinical
/// rows they signed still name them.
pub fn set_user_active(conn: &Connection, id: &str, active: bool) -> Result<()> {
    let changed = conn.execute("UPDATE staff SET active = ?2 WHERE id = ?1", (id, active))?;
    anyhow::ensure!(changed == 1, "that account no longer exists");
    Ok(())
}

/// Replace an account's secret. The kind does not change with it.
pub fn set_user_credential(conn: &Connection, id: &str, credential: &str) -> Result<()> {
    let changed = conn.execute(
        "UPDATE staff SET credential = ?2 WHERE id = ?1",
        (id, credential),
    )?;
    anyhow::ensure!(changed == 1, "that account no longer exists");
    Ok(())
}

/// First-run setup: the seeded owner row takes the chosen name, password
/// credential and password keyboard in one write.
pub fn setup_owner(conn: &Connection, id: &str, name: &str, credential: &str) -> Result<()> {
    let changed = conn.execute(
        "UPDATE staff SET name = ?2, credential = ?3, kind = 'password' WHERE id = ?1",
        (id, name, credential),
    )?;
    anyhow::ensure!(changed == 1, "that account no longer exists");
    Ok(())
}

/// Failures on record for an account, and the second it is locked until.
pub fn attempts(conn: &Connection, staff_id: &str) -> (u32, Option<i64>) {
    conn.query_row(
        "SELECT failures, locked_until FROM login_attempts WHERE staff_id = ?1",
        [staff_id],
        |row| Ok((row.get::<_, i64>(0)? as u32, row.get(1)?)),
    )
    .unwrap_or((0, None))
}

/// Remember a failed attempt and the lock it earned.
pub fn record_attempt(conn: &Connection, staff_id: &str, failures: u32, locked_until: Option<i64>) {
    if let Err(err) = conn.execute(
        "INSERT INTO login_attempts (staff_id, failures, locked_until) VALUES (?1, ?2, ?3)
         ON CONFLICT(staff_id) DO UPDATE SET failures = excluded.failures,
                                            locked_until = excluded.locked_until",
        (staff_id, failures as i64, locked_until),
    ) {
        // A clinic that cannot remember failures still lets the right PIN in;
        // it only loses the throttle, which is better than refusing everyone.
        eprintln!("could not record a failed sign-in for {staff_id}: {err}");
    }
}

/// A correct secret clears the record, so yesterday's mistakes do not count.
pub fn clear_attempts(conn: &Connection, staff_id: &str) {
    if let Err(err) = conn.execute("DELETE FROM login_attempts WHERE staff_id = ?1", [staff_id]) {
        eprintln!("could not clear failed sign-ins for {staff_id}: {err}");
    }
}
