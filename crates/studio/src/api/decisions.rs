use super::State;
use crate::http::{self, Reply, created, fail, not_found, ok};
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, Query, State as Ctx};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::get;
use sonic_core::compat;
use sonic_core::db::decisions;
use std::collections::HashMap;

pub fn routes() -> Router<State> {
    Router::new()
        .route("/api/decisions", get(list).post(create))
        .route("/api/decisions/{id}", get(one).patch(update).delete(remove))
        .route("/api/sessions/{id}/decisions", get(of_session))
        .route("/api/albums/{id}/decisions", get(of_album))
}

async fn list(Ctx(state): Ctx<State>, Query(query): Query<HashMap<String, String>>) -> Reply {
    let rows = state
        .db(move |conn| {
            let get = |key: &str| query.get(key).map(String::as_str);
            Ok(decisions::list(conn, get("album"), get("tier"), get("code"), get("session"))?)
        })
        .await?;
    ok(rows)
}

async fn of_session(Ctx(state): Ctx<State>, Path(id): Path<String>) -> Reply {
    ok(state.db(move |conn| Ok(decisions::list(conn, None, None, None, Some(&id))?)).await?)
}

async fn of_album(Ctx(state): Ctx<State>, Path(id): Path<String>) -> Reply {
    ok(state.db(move |conn| Ok(decisions::list(conn, Some(&id), None, None, None)?)).await?)
}

async fn create(Ctx(state): Ctx<State>, headers: HeaderMap, bytes: Bytes) -> Reply {
    let payload = http::body(&headers, &bytes);
    let missing: Vec<_> =
        ["code", "tier"].into_iter().filter(|key| http::text(&payload, key).is_empty()).collect();
    if !missing.is_empty() {
        return fail(400, format!("missing required field(s): {}", missing.join(", ")));
    }
    let tier = http::text(&payload, "tier");
    if !decisions::TIERS.contains(&tier) {
        let valid = compat::repr_list(&decisions::TIERS);
        return fail(400, format!("invalid tier: {tier} (must be one of {valid})"));
    }
    created(state.db(move |conn| Ok(decisions::create(conn, &payload)?)).await?)
}

async fn one(Ctx(state): Ctx<State>, Path(id): Path<String>) -> Reply {
    let Ok(id) = id.parse::<u32>() else { return not_found() };
    match state.db(move |conn| Ok(decisions::get(conn, id.into())?)).await? {
        Some(row) => ok(row),
        None => fail(404, "decision not found"),
    }
}

async fn update(Ctx(state): Ctx<State>, Path(id): Path<String>, headers: HeaderMap, bytes: Bytes) -> Reply {
    let Ok(id) = id.parse::<u32>() else { return not_found() };
    let payload = http::body(&headers, &bytes);
    if !["answer", "rationale", "source_doc"].iter().any(|key| payload.contains_key(*key)) {
        return fail(400, "supply at least one of: answer, rationale, source_doc");
    }
    match state.db(move |conn| Ok(decisions::update(conn, id.into(), &payload)?)).await? {
        Some(row) => ok(row),
        None => fail(404, "decision not found"),
    }
}

async fn remove(Ctx(state): Ctx<State>, Path(id): Path<String>) -> Reply {
    let Ok(id) = id.parse::<u32>() else { return not_found() };
    if state.db(move |conn| Ok(decisions::delete(conn, id.into())?)).await? {
        Ok(StatusCode::NO_CONTENT.into_response())
    } else {
        fail(404, "decision not found")
    }
}
