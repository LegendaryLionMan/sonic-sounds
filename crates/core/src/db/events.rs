//! Append-only event log. Pages poll it with `since_id`.

use super::{execute, row, rows, sessions, text};
use crate::{Row, compat};
use anyhow::{Context, Result};
use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use serde_json::Value;

#[derive(Default)]
pub struct NewEvent<'a> {
    pub id: Option<i64>,
    pub session: Option<&'a str>,
    pub album: Option<&'a str>,
    pub role: &'a str,
    pub kind: &'a str,
    pub content: Option<&'a str>,
    pub payload: Option<&'a Value>,
}

/// A chat message also counts as activity, so an ongoing chat is never auto-paused.
pub fn create(conn: &Connection, event: &NewEvent) -> Result<Row> {
    let payload = event.payload.filter(|p| !p.is_null()).map(|p| compat::json(p, false));
    execute(
        conn,
        "INSERT INTO events (id, session_id, album_id, role, kind, content, payload_json)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
        params![event.id, event.session, event.album, event.role, event.kind, event.content, payload],
    )?;
    let id = conn.last_insert_rowid();
    if let Some(session) = event.session
        && event.kind == "chat"
        && matches!(event.role, "user" | "assistant")
    {
        sessions::touch(conn, session)?;
    }
    get(conn, id)?.context("event missing after insert")
}

pub fn get(conn: &Connection, id: i64) -> Result<Option<Row>> {
    row(conn, "SELECT * FROM events WHERE id = ?", [id])
}

pub enum Scope<'a> {
    Session(&'a str),
    /// Includes build events, which belong to an album and to no session.
    Album(&'a str),
}

/// Oldest first. A negative `limit` means no limit.
pub fn list(
    conn: &Connection,
    scope: Scope,
    since_id: Option<i64>,
    since: Option<&str>,
    kind: Option<&str>,
    limit: i64,
) -> Result<Vec<Row>> {
    let (column, id) = match scope {
        Scope::Session(id) => ("session_id", id),
        Scope::Album(id) => ("album_id", id),
    };
    let mut query = format!("SELECT * FROM events WHERE {column} = ?");
    let mut values = vec![text(id)];
    if let Some(since_id) = since_id {
        query.push_str(" AND id > ?");
        values.push(Sql::Integer(since_id));
    }
    for (clause, value) in [(" AND created_at > ?", since), (" AND kind = ?", kind)] {
        if let Some(value) = value.filter(|v| !v.is_empty()) {
            query.push_str(clause);
            values.push(text(value));
        }
    }
    query.push_str(" ORDER BY id ASC LIMIT ?");
    values.push(Sql::Integer(limit));
    rows(conn, &query, params_from_iter(values))
}

pub fn latest_id(conn: &Connection, session: &str) -> Result<Option<i64>> {
    let query = "SELECT MAX(id) FROM events WHERE session_id = ?";
    Ok(conn.query_row(query, [session], |row| row.get(0)).optional()?.flatten())
}

/// API shape: `payload_json` text becomes a parsed `payload`.
pub fn normalize(mut event: Row) -> Row {
    let payload = event
        .shift_remove("payload_json")
        .and_then(|raw| raw.as_str().and_then(|raw| serde_json::from_str(raw).ok()))
        .unwrap_or(Value::Null);
    event.insert("payload".into(), payload);
    event
}
