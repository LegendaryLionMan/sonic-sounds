use super::State;
use crate::http::{self, Failure, Reply, created, fail, ok};
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, Query, State as Ctx};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use serde_json::json;
use sonic_core::Row;
use sonic_core::db::{Connection, albums, sessions};
use std::collections::HashMap;

pub fn routes() -> Router<State> {
    Router::new()
        .route("/api/sessions", get(list).post(open))
        .route("/api/sessions/{id}", get(one))
        .route("/api/sessions/{id}/pause", post(async |state, id| transition(state, id, "pause").await))
        .route("/api/sessions/{id}/resume", post(async |state, id| transition(state, id, "resume").await))
        .route("/api/sessions/{id}/complete", post(async |state, id| transition(state, id, "complete").await))
        .route("/api/sessions/{id}/idle_hours", get(idle))
        .route("/api/sessions/{id}/touch", post(touch))
}

async fn list(Ctx(state): Ctx<State>, Query(query): Query<HashMap<String, String>>) -> Reply {
    let filter = move |conn: &Connection| {
        let get = |key: &str| query.get(key).map(String::as_str);
        Ok(sessions::list_sessions(conn, get("album"), get("status"))?)
    };
    ok(state.db(filter).await?)
}

async fn open(Ctx(state): Ctx<State>, headers: HeaderMap, bytes: Bytes) -> Reply {
    let payload = http::body(&headers, &bytes);
    let session = state
        .db(move |conn| {
            let album = http::text(&payload, "album_id");
            if album.is_empty() {
                return fail(400, "missing required field: album_id");
            }
            if albums::get_album(conn, album)?.is_none() {
                return fail(400, format!("album not found: {album}"));
            }
            sessions::open_session(conn, album)?.ok_or_else(|| {
                let body = json!({"error": "max active sessions reached", "max": sessions::MAX_ACTIVE});
                Failure::Json(StatusCode::CONFLICT, body)
            })
        })
        .await?;
    created(session)
}

fn find(conn: &Connection, id: &str) -> Result<Row, Failure> {
    match sessions::get_session(conn, id)? {
        Some(session) => Ok(session),
        None => fail(404, "session not found"),
    }
}

async fn one(Ctx(state): Ctx<State>, Path(id): Path<String>) -> Reply {
    ok(state.db(move |conn| find(conn, &id)).await?)
}

async fn transition(Ctx(state): Ctx<State>, Path(id): Path<String>, action: &'static str) -> Reply {
    let session = state
        .db(move |conn| {
            let current = find(conn, &id)?;
            let status = current["status"].as_str().unwrap_or_default();
            type Change = fn(&Connection, &str) -> anyhow::Result<Option<Row>>;
            let (allowed, change): (&[&str], Change) = match action {
                "pause" => (&["active"], sessions::pause_session),
                "resume" => (&["paused", "blocked"], sessions::resume_session),
                _ => (&["active", "paused", "blocked"], sessions::complete_session),
            };
            if !allowed.contains(&status) {
                return fail(409, format!("cannot {action} session in status '{status}'"));
            }
            match change(conn, &id)? {
                Some(session) => Ok(session),
                None => fail(409, format!("session no longer in valid state for {action}")),
            }
        })
        .await?;
    ok(session)
}

async fn idle(Ctx(state): Ctx<State>, Path(id): Path<String>) -> Reply {
    let body = state
        .db(move |conn| match sessions::idle_hours(conn, &id)? {
            Some(hours) => Ok(json!({"session_id": id, "idle_hours": hours})),
            None => fail(404, "session not found"),
        })
        .await?;
    ok(body)
}

async fn touch(Ctx(state): Ctx<State>, Path(id): Path<String>) -> Reply {
    let body = state
        .db(move |conn| {
            if sessions::touch(conn, &id)? {
                Ok(json!({"session_id": id, "touched": true}))
            } else {
                fail(404, "session not found or not active")
            }
        })
        .await?;
    ok(body)
}
