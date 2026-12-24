//! SQLite in WAL mode. Every caller opens its own connection and drops it.

pub mod albums;
pub mod briefs;
pub mod decisions;
pub mod events;
pub mod jobs;
pub mod migrations;
pub mod pipeline;
pub mod queries;
pub mod seed;
pub mod sessions;

use crate::Row;
use anyhow::{Context, Result, anyhow, bail, ensure};
pub use rusqlite::Connection;
use rusqlite::types::{Value as Sql, ValueRef};
use rusqlite::{OpenFlags, Params};
use serde_json::Value;
use std::path::Path;
use std::time::Duration;

/// Opens a connection with the project's PRAGMAs applied.
pub fn open(path: &Path) -> Result<Connection> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    }
    let conn = Connection::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    conn.busy_timeout(Duration::from_millis(5000))?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA synchronous = NORMAL;
         PRAGMA cache_size = -8000; PRAGMA temp_store = MEMORY;",
    )?;
    Ok(conn)
}

pub fn open_read_only(path: &Path) -> Result<Connection> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("cannot open {}", path.display()))?;
    conn.busy_timeout(Duration::from_millis(5000))?;
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    Ok(conn)
}

/// Takes the write lock at once. A deferred transaction that reads first would
/// fail with "database is locked" when another writer commits in between.
pub fn transaction(conn: &Connection) -> Result<rusqlite::Transaction<'_>> {
    rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate).map_err(message)
}

/// Current UTC time in SQLite's own text format, so comparisons stay lexicographic.
pub fn now() -> String {
    let format = time::macros::format_description!("[year]-[month]-[day] [hour]:[minute]:[second]");
    time::OffsetDateTime::now_utc().format(&format).unwrap_or_default()
}

/// Same with milliseconds, for records that must stay strictly ordered.
pub fn now_ms() -> String {
    let format = time::macros::format_description!(
        "[year]-[month]-[day] [hour]:[minute]:[second].[subsecond digits:3]"
    );
    time::OffsetDateTime::now_utc().format(&format).unwrap_or_default()
}

/// JSON value to SQL parameter. Lists and objects are refused.
pub fn sql(value: &Value) -> Result<Sql> {
    Ok(match value {
        Value::Null => Sql::Null,
        Value::Bool(b) => Sql::Integer(i64::from(*b)),
        Value::Number(n) => match n.as_i64() {
            Some(n) => Sql::Integer(n),
            None => Sql::Real(n.as_f64().context("number out of range")?),
        },
        Value::String(s) => Sql::Text(s.clone()),
        Value::Array(_) => bail!("type 'list' is not supported"),
        Value::Object(_) => bail!("type 'dict' is not supported"),
    })
}

pub fn text(value: impl Into<String>) -> Sql {
    Sql::Text(value.into())
}

/// Runs a query and returns each row as a JSON object with the column names.
pub fn rows(conn: &Connection, query: &str, params: impl Params) -> Result<Vec<Row>> {
    let mut statement = conn.prepare(query).map_err(message)?;
    let names: Vec<String> = statement.column_names().into_iter().map(str::to_owned).collect();
    let mut cursor = statement.query(params).map_err(message)?;
    let mut out = Vec::new();
    while let Some(row) = cursor.next().map_err(message)? {
        let mut item = Row::new();
        for (index, name) in names.iter().enumerate() {
            let value = match row.get_ref(index)? {
                ValueRef::Null => Value::Null,
                ValueRef::Integer(n) => n.into(),
                ValueRef::Real(n) => n.into(),
                ValueRef::Text(t) => String::from_utf8_lossy(t).into_owned().into(),
                ValueRef::Blob(_) => bail!("unexpected binary column {name}"),
            };
            item.insert(name.clone(), value);
        }
        out.push(item);
    }
    Ok(out)
}

pub fn row(conn: &Connection, query: &str, params: impl Params) -> Result<Option<Row>> {
    Ok(rows(conn, query, params)?.into_iter().next())
}

pub fn count(conn: &Connection, query: &str, params: impl Params) -> Result<i64> {
    conn.query_row(query, params, |row| row.get(0)).map_err(message)
}

pub fn execute(conn: &Connection, query: &str, params: impl Params) -> Result<usize> {
    conn.execute(query, params).map_err(message)
}

/// SQLite's own message (`UNIQUE constraint failed: albums.id`), without the driver's prefix.
pub fn message(error: rusqlite::Error) -> anyhow::Error {
    match error {
        rusqlite::Error::SqliteFailure(_, Some(text)) => anyhow!(text),
        other => other.into(),
    }
}

/// `WHERE` clause from the filters that were given.
pub(crate) fn filter(filters: &[(&str, Option<&str>)]) -> (String, Vec<Sql>) {
    let given: Vec<_> = filters
        .iter()
        .filter_map(|(column, value)| value.filter(|v| !v.is_empty()).map(|v| (*column, v)))
        .collect();
    if given.is_empty() {
        return (String::new(), Vec::new());
    }
    let clauses: Vec<_> = given.iter().map(|(column, _)| format!("{column} ?")).collect();
    (format!("WHERE {}", clauses.join(" AND ")), given.iter().map(|(_, v)| text(*v)).collect())
}

/// Updates the listed columns, ignoring nulls and columns outside `allowed`.
pub(crate) fn update(
    conn: &Connection,
    table: &str,
    id: &str,
    fields: &Row,
    allowed: &[&str],
    stamp: bool,
) -> Result<()> {
    let mut sets = Vec::new();
    let mut values = Vec::new();
    for (key, value) in fields {
        if !value.is_null() && allowed.contains(&key.as_str()) {
            sets.push(format!("{key} = ?"));
            values.push(sql(value)?);
        }
    }
    if sets.is_empty() {
        return Ok(());
    }
    if stamp {
        sets.push("updated_at = datetime('now')".into());
    }
    values.push(text(id));
    let query = format!("UPDATE {table} SET {} WHERE id = ?", sets.join(", "));
    execute(conn, &query, rusqlite::params_from_iter(values))?;
    Ok(())
}

/// Consistent copy of a live database, including pages still in the WAL.
pub fn backup(source: &Path, target: &Path) -> Result<()> {
    ensure!(source.is_file(), "database not found: {}", source.display());
    ensure!(!target.exists(), "refusing to overwrite {}", target.display());
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let from = open_read_only(source)?;
    let mut to = Connection::open(target)?;
    rusqlite::backup::Backup::new(&from, &mut to)?.run_to_completion(256, Duration::ZERO, None)?;
    // One self-contained file: a backup must not depend on -wal and -shm siblings.
    to.execute_batch("PRAGMA journal_mode = DELETE;")?;
    check(&to)
}

/// Fails unless the database passes its integrity and foreign-key checks.
pub fn check(conn: &Connection) -> Result<()> {
    let state: String = conn.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    ensure!(state == "ok", "integrity check failed: {state}");
    ensure!(rows(conn, "PRAGMA foreign_key_check", [])?.is_empty(), "foreign key check failed");
    Ok(())
}

/// Replaces a database with a verified backup. The previous one is kept beside it.
/// The caller must hold the daemon lock.
pub fn restore(backup_file: &Path, target: &Path) -> Result<Option<std::path::PathBuf>> {
    check(&open_read_only(backup_file)?).context("the backup is not usable")?;
    let kept = if target.exists() {
        let kept = sibling(target, "before-restore");
        backup(target, &kept)?;
        Some(kept)
    } else {
        None
    };
    let staged = sibling(target, "restoring");
    backup(backup_file, &staged)?;
    for suffix in ["-wal", "-shm"] {
        let mut name = target.as_os_str().to_owned();
        name.push(suffix);
        if Path::new(&name).exists() {
            std::fs::remove_file(&name)?;
        }
    }
    std::fs::rename(&staged, target)?;
    Ok(kept)
}

/// Unused file name next to a database: `sonic-sounds.<label>-<time>.db`.
pub fn sibling(path: &Path, label: &str) -> std::path::PathBuf {
    let format = time::macros::format_description!("[year][month][day]-[hour][minute][second]");
    let stamp = time::OffsetDateTime::now_utc().format(&format).unwrap_or_default();
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    (0..)
        .map(|n| match n {
            0 => path.with_file_name(format!("{stem}.{label}-{stamp}.db")),
            n => path.with_file_name(format!("{stem}.{label}-{stamp}-{n}.db")),
        })
        .find(|candidate| !candidate.exists())
        .expect("an unused name always exists")
}
