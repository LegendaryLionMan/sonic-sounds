//! Locked decisions. Each walk appends; nothing is overwritten by code.

use super::{execute, now_ms, row, rows, sql, text};
use crate::Row;
use anyhow::{Context, Result};
use rusqlite::types::Value as Sql;
use rusqlite::{Connection, params_from_iter};
use serde_json::Value;

pub const TIERS: [&str; 3] = ["extra", "mandatory", "recommended"];

pub fn create(conn: &Connection, fields: &Row) -> Result<Row> {
    let columns = ["session_id", "album_id", "code", "tier", "question", "answer", "rationale", "source_doc"];
    let mut values = columns
        .iter()
        .map(|key| sql(fields.get(*key).unwrap_or(&Value::Null)))
        .collect::<Result<Vec<_>>>()?;
    values.push(text(now_ms()));
    execute(
        conn,
        "INSERT INTO decisions (session_id, album_id, code, tier, question, answer, rationale,
                                source_doc, locked_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        params_from_iter(values),
    )?;
    get(conn, conn.last_insert_rowid())?.context("decision missing after insert")
}

pub fn get(conn: &Connection, id: i64) -> Result<Option<Row>> {
    row(conn, "SELECT * FROM decisions WHERE id = ?", [id])
}

pub fn list(
    conn: &Connection,
    album: Option<&str>,
    tier: Option<&str>,
    code: Option<&str>,
    session: Option<&str>,
) -> Result<Vec<Row>> {
    let (clause, values) = super::filter(&[
        ("album_id =", album),
        ("tier =", tier),
        ("code =", code),
        ("session_id =", session),
    ]);
    rows(conn, &format!("SELECT * FROM decisions {clause} ORDER BY id ASC"), params_from_iter(values))
}

/// A key that is absent stays untouched; an explicit null clears the field.
pub fn update(conn: &Connection, id: i64, fields: &Row) -> Result<Option<Row>> {
    let mut sets = Vec::new();
    let mut values = Vec::new();
    for key in ["answer", "rationale", "source_doc"] {
        if let Some(value) = fields.get(key) {
            sets.push(format!("{key} = ?"));
            values.push(sql(value)?);
        }
    }
    if !sets.is_empty() {
        values.push(text(now_ms()));
        values.push(Sql::Integer(id));
        let query = format!("UPDATE decisions SET {}, locked_at = ? WHERE id = ?", sets.join(", "));
        execute(conn, &query, params_from_iter(values))?;
    }
    get(conn, id)
}

pub fn delete(conn: &Connection, id: i64) -> Result<bool> {
    Ok(execute(conn, "DELETE FROM decisions WHERE id = ?", [id])? > 0)
}
