//! Album sessions: `active → paused | done | blocked`, `paused → active | done`,
//! `blocked → active | paused | done`. `done` is terminal.

use super::{count, execute, now, row, rows};
use crate::Row;
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};

pub const MAX_ACTIVE: i64 = 3;
pub const IDLE_THRESHOLD_HOURS: f64 = 12.0;

const COUNT_ACTIVE: &str = "SELECT COUNT(*) FROM album_sessions WHERE status = 'active'";

/// Opens a session, or returns `None` when three are already active.
/// The immediate transaction keeps concurrent calls within the limit.
pub fn open_session(conn: &Connection, album: &str) -> Result<Option<Row>> {
    let tx = super::transaction(conn)?;
    if count(&tx, COUNT_ACTIVE, [])? >= MAX_ACTIVE {
        return Ok(None);
    }
    let id = uuid::Uuid::new_v4().to_string();
    let now = now();
    execute(
        &tx,
        "INSERT INTO album_sessions (id, album_id, status, last_activity_at, created_at)
         VALUES (?, ?, 'active', ?, ?)",
        params![id, album, now, now],
    )?;
    tx.commit()?;
    get_session(conn, &id)
}

pub fn get_session(conn: &Connection, id: &str) -> Result<Option<Row>> {
    row(conn, "SELECT * FROM album_sessions WHERE id = ?", [id])
}

fn changed(conn: &Connection, id: &str, updated: usize) -> Result<Option<Row>> {
    if updated == 0 { Ok(None) } else { get_session(conn, id) }
}

pub fn pause_session(conn: &Connection, id: &str) -> Result<Option<Row>> {
    let query = "UPDATE album_sessions SET status = 'paused', last_activity_at = ?
                 WHERE id = ? AND status IN ('active', 'blocked')";
    changed(conn, id, execute(conn, query, params![now(), id])?)
}

/// Returns `None` when the session cannot resume or three are already active.
pub fn resume_session(conn: &Connection, id: &str) -> Result<Option<Row>> {
    let query = format!(
        "UPDATE album_sessions SET status = 'active', last_activity_at = ?
         WHERE id = ? AND status IN ('paused', 'blocked') AND ({COUNT_ACTIVE}) < {MAX_ACTIVE}"
    );
    changed(conn, id, execute(conn, &query, params![now(), id])?)
}

pub fn complete_session(conn: &Connection, id: &str) -> Result<Option<Row>> {
    let query = "UPDATE album_sessions SET status = 'done', last_activity_at = ?1, closed_at = ?1
                 WHERE id = ?2 AND status IN ('active', 'paused', 'blocked')";
    changed(conn, id, execute(conn, query, params![now(), id])?)
}

pub fn list_sessions(conn: &Connection, album: Option<&str>, status: Option<&str>) -> Result<Vec<Row>> {
    let (clause, values) = super::filter(&[("album_id =", album), ("status =", status)]);
    let query = format!("SELECT * FROM album_sessions {clause} ORDER BY created_at DESC");
    rows(conn, &query, params_from_iter(values))
}

/// Records activity on an active session.
pub fn touch(conn: &Connection, id: &str) -> Result<bool> {
    let query = "UPDATE album_sessions SET last_activity_at = ? WHERE id = ? AND status = 'active'";
    Ok(execute(conn, query, params![now(), id])? > 0)
}

pub fn idle_hours(conn: &Connection, id: &str) -> Result<Option<f64>> {
    let query = "SELECT (julianday('now') - julianday(last_activity_at)) * 24.0
                 FROM album_sessions WHERE id = ?";
    Ok(conn.query_row(query, [id], |row| row.get(0)).optional()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{albums, migrations};

    fn seeded(path: &std::path::Path) -> Connection {
        migrations::run(path).unwrap();
        let conn = crate::db::open(path).unwrap();
        albums::create_artist(&conn, "a", "A", None, false).unwrap();
        let album = serde_json::json!({"id": "x", "title": "X", "primary_artist_id": "a"});
        albums::create_album(&conn, album.as_object().unwrap()).unwrap();
        conn
    }

    #[test]
    fn walks_the_state_machine_and_syncs_the_album() {
        let dir = tempfile::tempdir().unwrap();
        let conn = seeded(&dir.path().join("t.db"));
        let id = open_session(&conn, "x").unwrap().unwrap()["id"].as_str().unwrap().to_owned();
        assert!(resume_session(&conn, &id).unwrap().is_none());
        assert_eq!(pause_session(&conn, &id).unwrap().unwrap()["status"], "paused");
        assert!(pause_session(&conn, &id).unwrap().is_none());
        assert!(!touch(&conn, &id).unwrap());
        assert_eq!(albums::get_album(&conn, "x").unwrap().unwrap()["status"], "paused");
        assert_eq!(resume_session(&conn, &id).unwrap().unwrap()["status"], "active");
        assert_eq!(complete_session(&conn, &id).unwrap().unwrap()["status"], "done");
        assert!(complete_session(&conn, &id).unwrap().is_none());
        assert_eq!(albums::get_album(&conn, "x").unwrap().unwrap()["status"], "done");
    }

    #[test]
    fn concurrent_opens_never_exceed_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        seeded(&path);
        let opened = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..12)
                .map(|_| {
                    scope.spawn(|| {
                        let conn = crate::db::open(&path).unwrap();
                        open_session(&conn, "x").unwrap().is_some()
                    })
                })
                .collect();
            workers.into_iter().filter(|_| true).map(|w| w.join().unwrap()).filter(|ok| *ok).count()
        });
        assert_eq!(opened, 3);
    }
}
