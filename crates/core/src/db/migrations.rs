//! Versioned schema migrations, applied once each and rolled back on failure.

use super::{execute, open, sibling};
use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension};
use std::path::{Path, PathBuf};

pub struct Migration {
    pub version: i64,
    pub name: &'static str,
    pub sql: &'static str,
}

pub const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "initial_schema",
    sql: include_str!("../../migrations/001_initial_schema.sql"),
}];

#[derive(Debug, PartialEq)]
pub struct Report {
    pub schema_version: i64,
    pub applied: Vec<(i64, &'static str)>,
    pub skipped: Vec<(i64, &'static str)>,
    /// Copy made before changing a database that already held data.
    pub backup: Option<PathBuf>,
}

pub fn schema_version(conn: &Connection) -> Result<i64> {
    let exists: bool =
        conn.query_row("SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = 'db_meta')", [], |row| {
            row.get(0)
        })?;
    if !exists {
        return Ok(0);
    }
    let version: Option<String> = conn
        .query_row("SELECT value FROM db_meta WHERE key = 'schema_version'", [], |row| row.get(0))
        .optional()?;
    Ok(version.and_then(|value| value.parse().ok()).unwrap_or(0))
}

pub fn run(path: &Path) -> Result<Report> {
    apply(path, MIGRATIONS)
}

pub fn apply(path: &Path, migrations: &[Migration]) -> Result<Report> {
    let conn = open(path)?;
    let current = schema_version(&conn)?;
    let (skipped, pending): (Vec<_>, Vec<_>) =
        migrations.iter().partition(|migration| migration.version <= current);
    let tables: i64 =
        conn.query_row("SELECT COUNT(*) FROM sqlite_master WHERE type = 'table'", [], |r| r.get(0))?;
    let backup = if tables > 0 && !pending.is_empty() {
        let target = sibling(path, "before-migration");
        super::backup(path, &target).context("backup before migration")?;
        Some(target)
    } else {
        None
    };
    let mut applied = Vec::new();
    for migration in pending {
        step(&conn, migration)
            .with_context(|| format!("Migration {:03} ({}) failed", migration.version, migration.name))?;
        applied.push((migration.version, migration.name));
    }
    Ok(Report {
        schema_version: schema_version(&conn)?,
        applied,
        skipped: skipped.iter().map(|m| (m.version, m.name)).collect(),
        backup,
    })
}

fn step(conn: &Connection, migration: &Migration) -> Result<()> {
    let tx = super::transaction(conn)?;
    // Another process may have applied it while this one waited for the write lock.
    if schema_version(&tx)? >= migration.version {
        return Ok(());
    }
    tx.execute_batch(migration.sql).map_err(super::message)?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS db_meta (
             key TEXT PRIMARY KEY, value TEXT,
             updated_at TEXT NOT NULL DEFAULT (datetime('now')))",
    )?;
    execute(
        &tx,
        "INSERT INTO db_meta (key, value) VALUES ('schema_version', ?1)
         ON CONFLICT (key) DO UPDATE SET value = ?1, updated_at = datetime('now')",
        [migration.version.to_string()],
    )?;
    Ok(tx.commit()?)
}

#[cfg(test)]
pub(crate) fn memory() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch("PRAGMA foreign_keys = ON").unwrap();
    for migration in MIGRATIONS {
        step(&conn, migration).unwrap();
    }
    conn
}

#[cfg(test)]
pub(crate) fn memory_with_album(id: &str) -> Connection {
    let conn = memory();
    super::albums::create_artist(&conn, "a", "A", None, false).unwrap();
    let album = serde_json::json!({"id": id, "title": "X", "primary_artist_id": "a"});
    super::albums::create_album(&conn, album.as_object().unwrap()).unwrap();
    conn
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{backup, count, restore};

    #[test]
    fn migrating_twice_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let first = run(&path).unwrap();
        assert_eq!((first.schema_version, first.applied.len(), &first.backup), (1, 1, &None));
        let second = run(&path).unwrap();
        assert_eq!((second.applied.len(), second.skipped.len(), second.backup), (0, 1, None));
    }

    #[test]
    fn a_failed_migration_leaves_schema_and_version_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        run(&path).unwrap();
        let broken = [Migration { version: 2, name: "broken", sql: "CREATE TABLE half (id); SELECT nope;" }];
        let error = format!("{:#}", apply(&path, &broken).unwrap_err());
        assert!(error.contains("Migration 002 (broken) failed"), "{error}");
        let conn = open(&path).unwrap();
        assert_eq!(schema_version(&conn).unwrap(), 1);
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM sqlite_master WHERE name = 'half'", []).unwrap(), 0);
    }

    #[test]
    fn backs_up_existing_data_before_changing_it_and_restores_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dados é.db");
        run(&path).unwrap();
        let writer = open(&path).unwrap();
        execute(&writer, "INSERT INTO artists (id, name) VALUES ('a', 'A')", []).unwrap();
        // The row is still only in the WAL, because `writer` stays open.
        let next = [Migration { version: 2, name: "drop", sql: "DELETE FROM artists;" }];
        let copy = apply(&path, &next).unwrap().backup.unwrap();
        assert_eq!(count(&writer, "SELECT COUNT(*) FROM artists", []).unwrap(), 0);
        drop(writer);
        let kept = restore(&copy, &path).unwrap().unwrap();
        let conn = open(&path).unwrap();
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM artists", []).unwrap(), 1);
        assert_eq!(schema_version(&conn).unwrap(), 1);
        assert_eq!(count(&open(&kept).unwrap(), "SELECT COUNT(*) FROM artists", []).unwrap(), 0);
        assert!(backup(&path, &copy).is_err(), "never overwrites a backup");
    }

    #[test]
    fn refuses_a_damaged_backup() {
        let dir = tempfile::tempdir().unwrap();
        let (path, bad) = (dir.path().join("t.db"), dir.path().join("bad.db"));
        run(&path).unwrap();
        std::fs::write(&bad, b"not a database at all, just text that is long enough").unwrap();
        assert!(restore(&bad, &path).is_err());
        assert_eq!(schema_version(&open(&path).unwrap()).unwrap(), 1);
    }
}
