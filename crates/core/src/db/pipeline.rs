//! The 12-layer build pipeline declared in `pipeline-deps.json`.

use super::{execute, row};
use crate::compat;
use anyhow::{Context, Result, bail};
use rusqlite::{Connection, params};
use serde::Deserialize;

pub const LAYER_ORDER: [&str; 12] = [
    "01_brief",
    "02_lyrics_drafts",
    "03_lyrics_finalize",
    "04_vocal_recordings",
    "05_instrumental",
    "06_cover_art",
    "07_cassette_sticker",
    "08_audio_mastering",
    "09_metadata_isrc",
    "10_distribution",
    "11_press_kit",
    "12_finalize",
];

#[derive(Debug, Clone, Deserialize)]
pub struct Layer {
    pub id: String,
    pub display_name: String,
    pub depends_on: Vec<String>,
    pub approval_required: bool,
    pub mmx_action: Option<String>,
    pub output_table: String,
}

#[derive(Deserialize)]
struct Pipeline {
    days: Vec<Layer>,
}

/// Reads the file next to `site/`; the copy compiled in is the fallback.
pub fn layers() -> Result<Vec<Layer>> {
    let text = std::fs::read_to_string(crate::paths::root().join("pipeline-deps.json"))
        .unwrap_or_else(|_| include_str!("../../../../pipeline-deps.json").to_owned());
    let mut layers = serde_json::from_str::<Pipeline>(&text).context("pipeline-deps.json")?.days;
    layers.truncate(12);
    Ok(layers)
}

pub fn layer(id: &str) -> Result<Layer> {
    match layers()?.into_iter().find(|layer| layer.id == id) {
        Some(layer) => Ok(layer),
        None => bail!("unknown layer_id: {}", compat::repr(id)),
    }
}

fn state(conn: &Connection, album: &str, layer: &str) -> Result<Option<(String, bool)>> {
    let query = "SELECT status, approved_at FROM build_jobs WHERE album_id = ? AND layer_id = ?";
    Ok(row(conn, query, params![album, layer])?
        .map(|row| (row["status"].as_str().unwrap_or_default().to_owned(), !row["approved_at"].is_null())))
}

/// A layer runs once its dependencies are done and, if gated, it is approved.
pub fn can_run(conn: &Connection, layer: &Layer, album: &str) -> Result<bool> {
    let current = state(conn, album, &layer.id)?;
    if let Some((status, _)) = &current
        && matches!(status.as_str(), "done" | "running" | "blocked")
    {
        return Ok(false);
    }
    for dependency in &layer.depends_on {
        if state(conn, album, dependency)?.is_none_or(|(status, _)| status != "done") {
            return Ok(false);
        }
    }
    let approved = current.as_ref().is_some_and(|(_, approved)| *approved);
    let waiting = current.is_some_and(|(status, _)| status == "needs_approval");
    Ok(approved || !(layer.approval_required || waiting))
}

pub fn next_runnable(conn: &Connection, album: &str) -> Result<Vec<String>> {
    let mut ready = Vec::new();
    for layer in layers()? {
        if can_run(conn, &layer, album)? {
            ready.push(layer.id);
        }
    }
    Ok(ready)
}

/// Approves a gated layer that is already queued.
pub fn approve(conn: &Connection, id: &str, album: &str) -> Result<bool> {
    if !layer(id)?.approval_required {
        return Ok(false);
    }
    let query = "UPDATE build_jobs SET approved_at = CURRENT_TIMESTAMP, status = 'ready'
                 WHERE album_id = ? AND layer_id = ?";
    Ok(execute(conn, query, params![album, id])? > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{jobs, migrations::memory_with_album};

    #[test]
    fn the_declared_pipeline_matches_the_twelve_layers() {
        let layers = layers().unwrap();
        assert_eq!(layers.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), LAYER_ORDER);
        let gated: Vec<_> = layers.iter().filter(|l| l.approval_required).map(|l| &l.id[..2]).collect();
        assert_eq!(gated, ["02", "03", "06", "09", "11", "12"]);
    }

    #[test]
    fn dependencies_and_approval_gate_a_layer() {
        let conn = memory_with_album("x");
        assert_eq!(next_runnable(&conn, "x").unwrap(), ["01_brief"]);
        let id = jobs::queue(&conn, "x", "01_brief").unwrap()["id"].as_i64().unwrap();
        jobs::claim(&conn, id).unwrap();
        assert!(next_runnable(&conn, "x").unwrap().is_empty());
        jobs::succeed(&conn, id, None, 0.0).unwrap();
        assert!(next_runnable(&conn, "x").unwrap().is_empty(), "layer 02 needs approval");
        assert!(!approve(&conn, "02_lyrics_drafts", "x").unwrap(), "not queued yet");
        jobs::queue(&conn, "x", "02_lyrics_drafts").unwrap();
        assert!(approve(&conn, "02_lyrics_drafts", "x").unwrap());
        assert_eq!(next_runnable(&conn, "x").unwrap(), ["02_lyrics_drafts"]);
        assert!(!approve(&conn, "01_brief", "x").unwrap(), "layer 01 is not gated");
    }
}
