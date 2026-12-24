//! One concept brief per album, with the intake answers and the sonic DNA.

use super::{execute, now, row, rows};
use crate::{Row, compat};
use anyhow::{Context, Result};
use rusqlite::{Connection, params};
use serde_json::Value;

pub const MANDATORY: [&str; 9] = [
    "M01_concept",
    "M02_scope",
    "M03_genre",
    "M04_references",
    "M05_vocal",
    "M06_language",
    "M07_runtime",
    "M08_artist",
    "M09_sonicDNA",
];
const OPTIONAL: [&str; 13] = [
    "R09_title",
    "R10_tracklist",
    "R11_motif",
    "R12_production",
    "R13_lyricalSource",
    "R14_distribution",
    "E15_arc",
    "E16_influences",
    "E17_coverArt",
    "E18_anchor",
    "E19_pressScope",
    "E20_musicVideos",
    "E21_deadline",
];

/// Messages about missing or unknown answers. An empty list means complete.
pub fn validate(questions: &Row) -> Vec<String> {
    let empty = |id: &&str| match questions.get(*id) {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.trim().is_empty(),
        Some(_) => false,
    };
    let missing: Vec<_> = MANDATORY.iter().copied().filter(|id| empty(id)).collect();
    let mut unknown: Vec<_> = questions
        .keys()
        .filter(|key| !MANDATORY.contains(&key.as_str()) && !OPTIONAL.contains(&key.as_str()))
        .collect();
    unknown.sort();
    let mut errors = Vec::new();
    if !missing.is_empty() {
        errors.push(format!("missing or empty M-tier questions: {}", compat::repr_list(&missing)));
    }
    if !unknown.is_empty() {
        errors
            .push(format!("unknown question ids (forward-compat warning): {}", compat::repr_list(&unknown)));
    }
    errors
}

pub fn upsert(conn: &Connection, album: &str, brief: &Value, dna: Option<&Value>) -> Result<Row> {
    let brief = compat::json(brief, true);
    let dna = dna.filter(|v| !v.is_null()).map(|v| compat::json(v, false));
    execute(
        conn,
        "INSERT INTO album_briefs (album_id, brief_json, sonic_dna_json, generated_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?4)
         ON CONFLICT (album_id) DO UPDATE SET
             brief_json = excluded.brief_json,
             sonic_dna_json = COALESCE(excluded.sonic_dna_json, album_briefs.sonic_dna_json),
             updated_at = excluded.updated_at",
        params![album, brief, dna, now()],
    )?;
    get(conn, album)?.context("brief missing after upsert")
}

/// The stored row plus the parsed `brief`, `locked_decisions` and `sonic_dna`.
pub fn get(conn: &Connection, album: &str) -> Result<Option<Row>> {
    let Some(mut brief) = row(conn, "SELECT * FROM album_briefs WHERE album_id = ?", [album])? else {
        return Ok(None);
    };
    for name in ["brief", "locked_decisions", "sonic_dna"] {
        if let Some(raw) = brief[&format!("{name}_json")].as_str()
            && let Ok(parsed) = serde_json::from_str(raw)
        {
            brief.insert(name.into(), parsed);
        }
    }
    Ok(Some(brief))
}

pub fn list(conn: &Connection) -> Result<Vec<Row>> {
    rows(conn, "SELECT * FROM album_briefs ORDER BY updated_at DESC, rowid DESC", [])
}
