use super::State;
use crate::http::{self, Failure, FileOptions, Reply, created, fail, ok, reply};
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, Query, State as Ctx};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::routing::{get, post};
use serde_json::{Value, json};
use sonic_core::db::{Connection, albums, briefs, sessions};
use sonic_core::storage::{self, FOLDERS, Workspace, slugify_segment};
use sonic_core::{Row, compat, finalize};
use std::collections::HashMap;

type Params = Query<HashMap<String, String>>;

pub fn routes() -> Router<State> {
    Router::new()
        .route("/api/albums", get(list).post(create))
        .route("/api/albums/quick-create", post(quick_create))
        .route("/api/albums/{id}", get(one).patch(update))
        .route("/api/albums/{id}/archive", post(archive))
        .route("/api/albums/{id}/reopen", post(reopen))
        .route("/api/albums/{id}/finalize", post(finish))
        .route("/api/albums/{id}/tracks", get(tracks))
        .route("/api/albums/{id}/assets", get(assets))
        .route("/api/albums/{id}/sessions", get(album_sessions))
        .route("/api/albums/{id}/storage", get(inventory))
        .route("/api/albums/{id}/storage/file", get(storage_file))
        .route("/api/albums/{id}/scaffold", post(scaffold))
        .route("/api/tracks/{id}/lyrics", get(lyrics).put(save_lyrics))
}

fn known(conn: &Connection, id: &str) -> Result<Row, Failure> {
    match albums::get_album(conn, id)? {
        Some(album) => Ok(album),
        None => fail(404, "album not found"),
    }
}

/// Same check with the message used by the storage routes.
fn stored(conn: &Connection, id: &str) -> Result<Row, Failure> {
    match albums::get_album(conn, id)? {
        Some(album) => Ok(album),
        None => fail(404, format!("album not found: {id}")),
    }
}

fn workspace(id: &str) -> Result<Workspace, Failure> {
    Workspace::new(id).or_else(|error| fail(400, error.to_string()))
}

async fn list(Ctx(state): Ctx<State>, Query(query): Params) -> Reply {
    let rows = state
        .db(move |conn| {
            let mut rows = albums::list_albums(conn, query.get("status").map(String::as_str))?;
            for album in &mut rows {
                let count = albums::count_tracks(conn, album["id"].as_str().unwrap_or_default())?;
                album.insert("track_count".into(), count.into());
            }
            Ok(rows)
        })
        .await?;
    ok(rows)
}

async fn create(Ctx(state): Ctx<State>, headers: HeaderMap, bytes: Bytes) -> Reply {
    let payload = http::body(&headers, &bytes);
    for key in ["id", "title", "primary_artist_id"] {
        if !payload.get(key).is_some_and(compat::truthy) {
            return fail(400, format!("missing required field: {key}"));
        }
    }
    let id = payload["id"].as_str().unwrap_or_default();
    if let Err(error) = Workspace::new(id) {
        return fail(400, error.to_string());
    }
    let create = move |conn: &Connection| {
        albums::create_album(conn, &payload).or_else(|error| fail(409, error.to_string()))
    };
    created(state.db(create).await?)
}

async fn one(Ctx(state): Ctx<State>, Path(id): Path<String>) -> Reply {
    ok(state.db(move |conn| known(conn, &id)).await?)
}

async fn update(Ctx(state): Ctx<State>, Path(id): Path<String>, headers: HeaderMap, bytes: Bytes) -> Reply {
    let payload = http::body(&headers, &bytes);
    let album = state
        .db(move |conn| {
            known(conn, &id)?;
            match albums::update_album(conn, &id, &payload) {
                Ok(_) => known(conn, &id),
                Err(error) => fail(400, error.to_string()),
            }
        })
        .await?;
    ok(album)
}

async fn archive(Ctx(state): Ctx<State>, Path(id): Path<String>) -> Reply {
    let album = state
        .db(move |conn| {
            known(conn, &id)?;
            Ok(albums::set_album_status(conn, &id, "archived")?.unwrap_or_default())
        })
        .await?;
    ok(album)
}

async fn reopen(Ctx(state): Ctx<State>, Path(id): Path<String>) -> Reply {
    let album = state
        .db(move |conn| {
            let status = known(conn, &id)?["status"].as_str().unwrap_or_default().to_owned();
            if !matches!(status.as_str(), "done" | "archived") {
                let error = format!(
                    "album is in status {}; reopen only applies to done or archived",
                    compat::repr(&status)
                );
                let body = json!({"error": error, "current_status": status});
                return Err(Failure::Json(StatusCode::CONFLICT, body));
            }
            Ok(albums::set_album_status(conn, &id, "active")?.unwrap_or_default())
        })
        .await?;
    ok(album)
}

async fn finish(Ctx(state): Ctx<State>, Path(id): Path<String>, headers: HeaderMap, bytes: Bytes) -> Reply {
    let payload = http::body(&headers, &bytes);
    let mut options = finalize::Options::default();
    for (key, target) in
        [("target_lufs", &mut options.target_lufs), ("true_peak_dbtp", &mut options.true_peak)]
    {
        match payload.get(key) {
            None => {}
            Some(value) => {
                match value.as_f64().or_else(|| value.as_str()?.trim().parse().ok()).filter(|n| n.is_finite())
                {
                    Some(number) => *target = number,
                    None => return fail(400, format!("{key} must be a number")),
                }
            }
        }
    }
    options.skip_mastering = payload.get("skip_mastering").is_some_and(compat::truthy);
    options.id3 = payload.get("apply_id3").is_none_or(compat::truthy);
    let (db, album) = (state.db.clone(), id.clone());
    match tokio::task::spawn_blocking(move || finalize::run(&db, &album, &options)).await? {
        Ok(Some(result)) => ok(result),
        Ok(None) => {
            let error = format!("album not found: {}", compat::repr(&id));
            Ok(reply(StatusCode::NOT_FOUND, json!({"error": error, "ok": false})))
        }
        Err(error) => {
            log::error!("finalize failed for {id}: {error:#}");
            Ok(reply(StatusCode::INTERNAL_SERVER_ERROR, json!({"error": format!("{error:#}"), "ok": false})))
        }
    }
}

async fn tracks(Ctx(state): Ctx<State>, Path(id): Path<String>) -> Reply {
    ok(state.db(move |conn| Ok(albums::list_tracks(conn, &id)?)).await?)
}

async fn assets(Ctx(state): Ctx<State>, Path(id): Path<String>, Query(query): Params) -> Reply {
    let list =
        move |conn: &Connection| Ok(albums::list_assets(conn, &id, query.get("kind").map(String::as_str))?);
    ok(state.db(list).await?)
}

async fn album_sessions(Ctx(state): Ctx<State>, Path(id): Path<String>) -> Reply {
    ok(state.db(move |conn| Ok(sessions::list_sessions(conn, Some(&id), None)?)).await?)
}

/// Artist, album, tracks, brief, folders and session from one form.
async fn quick_create(Ctx(state): Ctx<State>, headers: HeaderMap, bytes: Bytes) -> Reply {
    let payload = http::body(&headers, &bytes);
    created(state.db(move |conn| quick(conn, &payload)).await?)
}

fn quick(conn: &Connection, payload: &Row) -> Result<Value, Failure> {
    let text = |key: &str| http::text(payload, key);
    let given = |value: &str| Some(value.to_owned()).filter(|value| !value.is_empty());
    let title = text("title");
    if title.is_empty() {
        return fail(400, "missing required field: title");
    }
    let artist_name = given(text("artist")).unwrap_or_else(|| "Maren Sol".into());
    let dna = given(text("sonic_dna")).or_else(|| given(text("m09_sonic_dna")));
    let (prompt, vibe) = (text("prompt"), text("vibe"));

    // One transaction: a failure leaves no half-created album behind.
    let tx = sonic_core::db::transaction(conn)?;
    let id = match text("id") {
        "" => {
            let base = slugify_segment(title);
            let mut id = base.clone();
            let mut suffix = 2;
            while albums::get_album(&tx, &id)?.is_some() {
                id = format!("{base}-{suffix}");
                suffix += 1;
            }
            id
        }
        id if Workspace::new(id).is_err() => return fail(400, "invalid album id"),
        id if albums::get_album(&tx, id)?.is_some() => {
            return fail(409, format!("album already exists: {id}"));
        }
        id => id.to_owned(),
    };
    let artist_id = given(text("artist_id")).unwrap_or_else(|| slugify_segment(&artist_name));
    let artist = match albums::get_artist(&tx, &artist_id)? {
        Some(artist) => artist,
        None => {
            let persona =
                given(vibe).or_else(|| dna.clone()).unwrap_or_else(|| "AI-assisted studio artist".into());
            albums::create_artist(&tx, &artist_id, &artist_name, Some(&persona), true)
                .or_else(|error| fail(409, error.to_string()))?
        }
    };
    let fields = json!({"id": id, "title": title, "primary_artist_id": artist["id"], "m09_sonic_dna": dna});
    let album = albums::create_album(&tx, fields.as_object().unwrap_or(payload))?;

    let mut tracks = Vec::new();
    for (index, item) in payload.get("tracks").and_then(Value::as_array).into_iter().flatten().enumerate() {
        let (title, mood, duration) = match item {
            Value::String(title) => (title.trim(), vibe, Value::Null),
            Value::Object(item) => {
                let mood = Some(http::text(item, "mood")).filter(|mood| !mood.is_empty()).unwrap_or(vibe);
                (http::text(item, "title"), mood, item.get("duration_sec").cloned().unwrap_or_default())
            }
            _ => continue,
        };
        if title.is_empty() {
            continue;
        }
        let mood = Some(mood).filter(|mood| !mood.is_empty());
        let track = albums::create_track(&tx, &id, index as i64 + 1, title, mood, &duration)
            .or_else(|error| fail(400, format!("track {}: {error}", index + 1)))?;
        tracks.push(track);
    }

    let dna_text = dna.clone().unwrap_or_default();
    let concept = [prompt, vibe, title].into_iter().find(|text| !text.is_empty());
    let brief_dna = json!({"raw": dna_text, "vibe": vibe, "bpm": payload.get("bpm")});
    let brief = json!({
        "questions": {
            "M01_concept": concept, "M03_genre": dna_text, "M08_artist": artist_name, "M09_sonicDNA": dna_text,
        },
        "sonic_dna": brief_dna,
    });
    briefs::upsert(&tx, &id, &brief, Some(&brief_dna))?;
    tx.commit()?;

    let wanted = |key: &str| payload.get(key) != Some(&Value::Bool(false));
    let folders = if wanted("scaffold") {
        Some(Workspace::new(&id)?.scaffold(Some(title), Some(&artist_name), dna.as_deref())?)
    } else {
        None
    };
    let (mut session, mut note) = (None, None);
    if wanted("open_session") {
        match sessions::open_session(conn, &id) {
            Ok(Some(opened)) => session = Some(opened),
            Ok(None) => {
                note = Some(
                    "Max active sessions limit reached; open manually after pausing another session."
                        .to_owned(),
                );
            }
            Err(error) => note = Some(error.to_string()),
        }
    }
    Ok(json!({
        "album": album, "artist": artist, "tracks": tracks, "session": session, "session_note": note,
        "workspace": folders,
    }))
}

async fn inventory(Ctx(state): Ctx<State>, Path(id): Path<String>) -> Reply {
    let list = move |conn: &Connection| {
        stored(conn, &id)?;
        Ok(workspace(&id)?.inventory())
    };
    ok(state.db(list).await?)
}

async fn scaffold(Ctx(state): Ctx<State>, Path(id): Path<String>) -> Reply {
    let result = state
        .db(move |conn| {
            let album = stored(conn, &id)?;
            let artist = albums::get_artist(conn, album["primary_artist_id"].as_str().unwrap_or_default())?;
            let artist = artist.as_ref().and_then(|artist| artist["name"].as_str());
            Ok(workspace(&id)?.scaffold(album["title"].as_str(), artist, album["m09_sonic_dna"].as_str())?)
        })
        .await?;
    ok(result)
}

async fn storage_file(
    Ctx(state): Ctx<State>,
    Path(id): Path<String>,
    Query(query): Params,
    method: Method,
    headers: HeaderMap,
) -> Reply {
    let rel = query.get("path").map(|path| path.trim().to_owned()).unwrap_or_default();
    if rel.is_empty() {
        return fail(400, "missing required query param: path");
    }
    let path = state
        .db(move |conn| {
            stored(conn, &id)?;
            match workspace(&id)?.resolve(&rel, &FOLDERS) {
                Ok(Some(path)) => Ok(path),
                Ok(None) => fail(404, format!("file not found: {rel}")),
                Err(error) => fail(403, error.to_string()),
            }
        })
        .await?;
    let plain = matches!(storage::extension(&path).as_str(), "md" | "lrc" | "txt");
    let options = FileOptions {
        mime: plain.then_some("text/plain; charset=utf-8"),
        download: query.get("download").is_some_and(|value| matches!(value.as_str(), "1" | "true" | "yes")),
        ..Default::default()
    };
    http::file(&method, &headers, &path, options).await
}

fn track(conn: &Connection, id: &str) -> Result<(Row, Workspace), Failure> {
    let Some(track) = albums::get_track(conn, id)? else {
        return fail(404, format!("track not found: {id}"));
    };
    let space = workspace(track["album_id"].as_str().unwrap_or_default())?;
    Ok((track, space))
}

async fn lyrics(Ctx(state): Ctx<State>, Path(id): Path<String>) -> Reply {
    let read = move |conn: &Connection| {
        let (track, space) = track(conn, &id)?;
        Ok(space.read_lyrics(&track)?)
    };
    ok(state.db(read).await?)
}

async fn save_lyrics(
    Ctx(state): Ctx<State>,
    Path(id): Path<String>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Reply {
    let payload = http::body(&headers, &bytes);
    let saved = state
        .db(move |conn| {
            let (row, space) = track(conn, &id)?;
            let given = |key: &str| payload.get(key).filter(|value| !value.is_null());
            let (markdown, lrc) = (given("markdown"), given("lrc"));
            if markdown.is_none() && lrc.is_none() {
                return fail(400, "provide markdown and/or lrc");
            }
            for (key, value) in [("markdown", markdown), ("lrc", lrc)] {
                if value.is_some_and(|value| !value.is_string()) {
                    return fail(400, format!("{key} must be a string"));
                }
            }
            let changes =
                space.write_lyrics(&row, markdown.and_then(Value::as_str), lrc.and_then(Value::as_str))?;
            let row = albums::update_track(conn, &id, &changes)?.unwrap_or(row);
            Ok(space.read_lyrics(&row)?)
        })
        .await?;
    ok(saved)
}
