//! Runs one build job from claim to final status, recording events.

use crate::db::events::{self, NewEvent};
use crate::db::{self, jobs, pipeline};
use crate::mmx::Client;
use crate::{Row, Value, compat, invoke};
use anyhow::Result;
use rusqlite::Connection;
use serde_json::json;
use std::path::Path;
use std::time::Instant;

#[derive(Debug)]
pub enum Outcome {
    Succeeded {
        output_path: Option<String>,
        elapsed: f64,
    },
    Failed {
        exit_code: i32,
        error: String,
        elapsed: f64,
    },
    /// Another request is already running this job. Nothing was started.
    Busy,
    NotFound,
}

fn record(conn: &Connection, album: &str, content: String, payload: Value) -> Result<()> {
    let event = NewEvent {
        album: Some(album),
        role: "system",
        kind: "log",
        content: Some(&content),
        payload: Some(&payload),
        ..Default::default()
    };
    events::create(conn, &event)?;
    Ok(())
}

/// No database transaction stays open while the generation runs, so the rest
/// of the studio keeps working.
pub fn run_job(
    db_path: &Path,
    client: &Client,
    id: i64,
    base: &Path,
    options: &Row,
    retry: bool,
) -> Result<Outcome> {
    let conn = db::open(db_path)?;
    let Some(job) = jobs::get(&conn, id)? else { return Ok(Outcome::NotFound) };
    let field = |key: &str| job[key].as_str().unwrap_or_default().to_owned();
    let (album, layer_id) = (field("album_id"), field("layer_id"));
    let layer = match pipeline::layer(&layer_id) {
        Ok(layer) => layer,
        Err(error) => {
            let error = error.to_string();
            jobs::fail(&conn, id, &error, 1, "failed")?;
            return Ok(Outcome::Failed { exit_code: 1, error, elapsed: 0.0 });
        }
    };
    if !jobs::claim(&conn, id)? {
        return Ok(Outcome::Busy);
    }
    let start = Instant::now();
    let action = layer.mmx_action.as_deref();
    let shown = action.map_or_else(|| "None".to_owned(), compat::repr);
    let payload = |phase: &str, extra: Value| {
        let mut payload = json!({"job_id": id, "layer_id": layer_id, "phase": phase});
        if let (Some(target), Value::Object(extra)) = (payload.as_object_mut(), extra) {
            target.extend(extra);
        }
        payload
    };
    let result = record(
        &conn,
        &album,
        format!("build_started: layer={layer_id} action={shown}"),
        payload("build_started", Value::Null),
    )
    .and_then(|()| invoke::invoke(client, action, &album, &layer_id, base, options, retry));
    let elapsed = start.elapsed().as_secs_f64();
    match result {
        Ok(result) if result.ok() => {
            jobs::succeed(&conn, id, result.output_path.as_deref(), elapsed)?;
            let extra = json!({"output_path": result.output_path, "elapsed_sec": elapsed});
            record(
                &conn,
                &album,
                format!("build_succeeded: {layer_id} in {elapsed:.1}s"),
                payload("build_succeeded", extra),
            )?;
            Ok(Outcome::Succeeded { output_path: result.output_path, elapsed })
        }
        Ok(result) => {
            let head = |n: usize| result.stderr.chars().take(n).collect::<String>();
            let reason = if result.stderr.is_empty() { "(no stderr)".into() } else { head(200) };
            let error = format!("mmx exited {}: {reason}", result.exit_code);
            jobs::fail(&conn, id, &error, result.exit_code, "blocked")?;
            let stderr = Some(head(500)).filter(|text| !text.is_empty());
            let extra = json!({"exit_code": result.exit_code, "stderr": stderr});
            record(
                &conn,
                &album,
                format!("build_failed: {layer_id} rc={}", result.exit_code),
                payload("build_failed", extra),
            )?;
            Ok(Outcome::Failed { exit_code: result.exit_code, error, elapsed })
        }
        Err(error) => {
            let error = format!("{error:#}");
            log::error!("build job {id} failed: {error}");
            jobs::fail(&conn, id, &error, 1, "blocked")?;
            record(
                &conn,
                &album,
                format!("build_crashed: {layer_id} {error}"),
                payload("build_crashed", json!({"error": error})),
            )?;
            Ok(Outcome::Failed { exit_code: 1, error, elapsed })
        }
    }
}
