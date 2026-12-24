use super::State;
use crate::http::{self, Reply, created, fail, not_found, ok};
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, Query, State as Ctx};
use axum::http::HeaderMap;
use axum::routing::get;
use serde_json::{Value, json};
use sonic_core::compat;
use sonic_core::db::events::{self, NewEvent, Scope};
use sonic_core::db::sessions;
use std::collections::HashMap;

type Params = Query<HashMap<String, String>>;

pub fn routes() -> Router<State> {
    Router::new()
        .route("/api/events", get(list).post(create))
        .route("/api/events/{id}", get(one))
        .route("/api/sessions/{id}/events", get(of_session))
        .route("/api/sessions/{id}/events/latest_id", get(latest))
}

/// `since_id` is the polling cursor. It applies before `limit`, so a poller
/// that is far behind still advances page by page.
async fn search(state: State, session: Option<String>, query: HashMap<String, String>) -> Reply {
    let get = |key: &str| query.get(key).map(String::as_str);
    let Ok(limit) = get("limit").unwrap_or("100").trim().parse::<i64>() else {
        return fail(400, "limit must be an integer");
    };
    let since_id = match get("since_id").map(|id| id.trim().parse::<i64>()) {
        Some(Err(_)) => return fail(400, "since_id must be an integer"),
        Some(Ok(id)) => Some(id),
        None => None,
    };
    let given = |key: &str| get(key).filter(|value| !value.is_empty()).map(str::to_owned);
    let (session, album) = (session.or_else(|| given("session")), given("album"));
    let (since, kind) = (given("since"), given("kind"));
    if session.is_none() && album.is_none() {
        return fail(400, "session or album query param is required");
    }
    let found = state
        .db(move |conn| {
            let scope = match (&session, &album) {
                (Some(id), _) => Scope::Session(id),
                (None, Some(id)) => Scope::Album(id),
                (None, None) => return Ok(Vec::new()),
            };
            Ok(events::list(conn, scope, since_id, since.as_deref(), kind.as_deref(), limit.min(500))?)
        })
        .await?;
    ok(found.into_iter().map(|event| Value::Object(events::normalize(event))).collect::<Vec<_>>())
}

async fn list(Ctx(state): Ctx<State>, Query(query): Params) -> Reply {
    search(state, None, query).await
}

async fn of_session(Ctx(state): Ctx<State>, Path(id): Path<String>, Query(query): Params) -> Reply {
    search(state, Some(id), query).await
}

async fn create(Ctx(state): Ctx<State>, headers: HeaderMap, bytes: Bytes) -> Reply {
    const ROLES: [&str; 4] = ["assistant", "system", "tool", "user"];
    const KINDS: [&str; 5] = ["build", "chat", "log", "quota", "system"];
    let payload = http::body(&headers, &bytes);
    let (session, role, kind) =
        (http::text(&payload, "session_id"), http::text(&payload, "role"), http::text(&payload, "kind"));
    let missing: Vec<_> = [("session_id", session), ("role", role), ("kind", kind)]
        .iter()
        .filter(|(_, value)| value.is_empty())
        .map(|(name, _)| *name)
        .collect();
    if !missing.is_empty() {
        return fail(400, format!("missing required field(s): {}", missing.join(", ")));
    }
    for (name, value, valid) in [("role", role, &ROLES[..]), ("kind", kind, &KINDS[..])] {
        if !valid.contains(&value) {
            return fail(
                400,
                format!("invalid {name}: {value} (must be one of {})", compat::repr_list(valid)),
            );
        }
    }
    let event = state
        .db(move |conn| {
            let session = http::text(&payload, "session_id");
            if sessions::get_session(conn, session)?.is_none() {
                return fail(400, format!("session not found: {session}"));
            }
            let event = NewEvent {
                id: payload.get("event_id").and_then(Value::as_i64),
                session: Some(session),
                album: payload.get("album_id").and_then(Value::as_str),
                role: http::text(&payload, "role"),
                kind: http::text(&payload, "kind"),
                content: payload.get("content").and_then(Value::as_str),
                payload: payload.get("payload"),
            };
            Ok(events::create(conn, &event)?)
        })
        .await?;
    created(events::normalize(event))
}

async fn one(Ctx(state): Ctx<State>, Path(id): Path<String>) -> Reply {
    let Ok(id) = id.parse::<u32>() else { return not_found() };
    match state.db(move |conn| Ok(events::get(conn, id.into())?)).await? {
        Some(event) => ok(events::normalize(event)),
        None => fail(404, "event not found"),
    }
}

async fn latest(Ctx(state): Ctx<State>, Path(id): Path<String>) -> Reply {
    ok(state
        .db(move |conn| Ok(json!({"latest_event_id": events::latest_id(conn, &id)?, "session_id": id})))
        .await?)
}
