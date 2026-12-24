//! Build jobs. An invocation may cost money, so a job never runs twice at once.

use super::State;
use super::files::unknown;
use crate::http::{self, Reply, fail, not_found, ok, reply};
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, Query, State as Ctx};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use serde_json::{Value, json};
use sonic_core::db::{albums, jobs, pipeline};
use sonic_core::runner::{self, Outcome};
use sonic_core::{Row, compat, paths};
use std::collections::HashMap;
use std::path::PathBuf;

pub fn routes() -> Router<State> {
    Router::new()
        .route("/api/build/invoke", post(invoke))
        .route("/api/build/jobs", get(list))
        .route("/api/build/jobs/{id}", get(one))
        .route("/api/build/jobs/{id}/cancel", post(cancel))
}

const OPTIONS: [&str; 20] = [
    "prompt",
    "duration_sec",
    "lyrics",
    "instrumental",
    "size",
    "aspect_ratio",
    "model",
    "area",
    "output_format",
    "ref_images",
    "voice",
    "emotion",
    "audio_file",
    "image_path",
    "image",
    "last_frame",
    "duration",
    "ratio",
    "query",
    "system",
];

fn decorate(mut job: Row) -> Row {
    let status = jobs::ui_status(job["status"].as_str().unwrap_or("unknown")).to_owned();
    job.insert("ui_status".into(), status.into());
    job
}

async fn invoke(Ctx(state): Ctx<State>, headers: HeaderMap, bytes: Bytes) -> Reply {
    let payload = http::body(&headers, &bytes);
    let field = |key: &str| payload.get(key).cloned().unwrap_or_default();
    let (album, layer) = (field("album_id"), field("layer_id"));
    if !compat::truthy(&album) || !compat::truthy(&layer) {
        return fail(400, "album_id and layer_id are required");
    }
    let (Some(album_id), Some(layer_id)) =
        (album.as_str().map(str::to_owned), layer.as_str().map(str::to_owned))
    else {
        return fail(400, "album_id and layer_id must be strings");
    };
    if pipeline::layer(&layer_id).is_err() {
        return fail(400, unknown("layer_id", &layer));
    }
    let job = state
        .db(move |conn| {
            if albums::get_album(conn, &album_id)?.is_none() {
                return fail(400, unknown("album_id", &album));
            }
            Ok(jobs::queue(conn, &album_id, &layer_id)?)
        })
        .await?;
    let id = job["id"].as_i64().unwrap_or_default();
    if !payload.get("synchronous").is_none_or(compat::truthy) {
        return Ok(reply(
            StatusCode::ACCEPTED,
            json!({"job_id": id, "status": job["status"], "queued": true}),
        ));
    }
    let base = match http::text(&payload, "output_base") {
        "" => paths::albums_root(),
        base => PathBuf::from(base),
    };
    let options: Row = payload.into_iter().filter(|(key, _)| OPTIONS.contains(&key.as_str())).collect();
    // The work goes on if the client leaves, so its result is always recorded.
    let (db, mmx) = (state.db.clone(), state.mmx.clone());
    let outcome =
        tokio::task::spawn_blocking(move || runner::run_job(&db, &mmx, id, &base, &options, false)).await??;
    let row = state.db(move |conn| Ok(jobs::get(conn, id)?)).await?;
    let status = row.map(|row| row["status"].clone()).unwrap_or_default();
    let body = |code: i32, output: Option<String>, error: Option<String>, elapsed: f64| {
        json!({
            "job_id": id, "status": status, "exit_code": code, "output_path": output, "error": error,
            "elapsed_sec": elapsed,
        })
    };
    match outcome {
        Outcome::Succeeded { output_path, elapsed } => ok(body(0, output_path, None, elapsed)),
        Outcome::Failed { exit_code, error, elapsed } => {
            Ok(reply(StatusCode::INTERNAL_SERVER_ERROR, body(exit_code, None, Some(error), elapsed)))
        }
        Outcome::Busy => {
            let error = format!("job {id} is already running");
            Ok(reply(
                StatusCode::CONFLICT,
                json!({"error": error, "job_id": id, "current_status": "running"}),
            ))
        }
        Outcome::NotFound => fail(404, format!("job {id} not found")),
    }
}

async fn one(Ctx(state): Ctx<State>, Path(id): Path<String>) -> Reply {
    let Ok(id) = id.parse::<u32>() else { return not_found() };
    match state.db(move |conn| Ok(jobs::get(conn, id.into())?)).await? {
        Some(job) => ok(decorate(job)),
        None => fail(404, format!("job {id} not found")),
    }
}

/// Only a queued job can be cancelled. Stopping the daemon ends running ones.
async fn cancel(Ctx(state): Ctx<State>, Path(id): Path<String>) -> Reply {
    let Ok(id) = id.parse::<u32>() else { return not_found() };
    let status = state
        .db(move |conn| {
            let Some(job) = jobs::get(conn, id.into())? else {
                return fail(404, format!("job {id} not found"));
            };
            if job["status"] == "todo" {
                jobs::fail(conn, id.into(), "cancelled by user", 1, "blocked")?;
            }
            Ok(job["status"].as_str().unwrap_or_default().to_owned())
        })
        .await?;
    if status == "todo" {
        return ok(json!({"job_id": id, "status": "blocked"}));
    }
    let error = format!("cannot cancel job in status {}", compat::repr(&status));
    Ok(reply(StatusCode::CONFLICT, json!({"error": error, "current_status": status})))
}

async fn list(Ctx(state): Ctx<State>, Query(query): Query<HashMap<String, String>>) -> Reply {
    let rows = state
        .db(move |conn| {
            let get = |key: &str| query.get(key).map(String::as_str);
            Ok(jobs::list(conn, get("album_id"), get("layer_id"), get("status"), None)?)
        })
        .await?;
    ok(rows.into_iter().map(|job| Value::Object(decorate(job))).collect::<Vec<_>>())
}
