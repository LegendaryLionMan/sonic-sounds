//! Read-only summaries for the CLI and the health endpoint.

use super::{count, rows};
use crate::{Row, compat};
use anyhow::Result;
use rusqlite::Connection;
use serde_json::Value;

pub fn global_status(conn: &Connection) -> Result<Row> {
    let mut quota = Row::new();
    let query = "SELECT model_kind, interval_pct FROM quota_snapshots
                 ORDER BY captured_at DESC LIMIT 2";
    for snapshot in rows(conn, query, [])? {
        let kind = snapshot["model_kind"].as_str().unwrap_or_default().to_owned();
        quota.insert(kind, snapshot["interval_pct"].clone());
    }
    let mut status = Row::new();
    for (key, query) in [
        ("active_sessions", "SELECT COUNT(*) FROM album_sessions WHERE status = 'active'"),
        ("paused_sessions", "SELECT COUNT(*) FROM album_sessions WHERE status = 'paused'"),
        ("done_albums", "SELECT COUNT(*) FROM albums WHERE status = 'done'"),
        ("total_albums", "SELECT COUNT(*) FROM albums"),
        ("total_tracks", "SELECT COUNT(*) FROM tracks"),
    ] {
        status.insert(key.into(), count(conn, query, [])?.into());
    }
    status.insert("quota_remaining".into(), quota.into());
    Ok(status)
}

pub fn status_lines(status: &Row) -> String {
    let quota = |kind: &str| match &status["quota_remaining"][kind] {
        Value::Null => "N/A".to_owned(),
        value => format!("{}%", compat::json(value, false)),
    };
    format!(
        "active sessions: {}/3\npaused: {}\ndone albums: {}/{}\nquota remaining: general {}, video {}",
        status["active_sessions"],
        status["paused_sessions"],
        status["done_albums"],
        status["total_albums"],
        quota("general"),
        quota("video"),
    )
}
