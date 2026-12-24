//! The 26-question intake. A submission creates the album when needed.

use super::State;
use crate::http::{self, Failure, Reply, fail, ok};
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State as Ctx};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use serde_json::{Value, json};
use sonic_core::db::{Connection, albums, briefs, sessions};
use sonic_core::{Row, compat, storage::Workspace};

pub fn routes() -> Router<State> {
    Router::new()
        .route("/api/intake/submit", post(submit))
        .route("/api/intake/brief/{id}", get(brief))
        .route("/api/intake/briefs", get(list))
}

/// Merges `M04_ref1..3` into the `M04_references` list.
fn merge_references(mut questions: Row) -> Row {
    let mut references = Vec::new();
    for key in ["M04_ref1", "M04_ref2", "M04_ref3"] {
        match questions.shift_remove(key) {
            Some(Value::String(text)) if !text.trim().is_empty() => references.push(Value::String(text)),
            Some(Value::Array(items)) => references.extend(items.into_iter().filter(compat::truthy)),
            _ => {}
        }
    }
    if !references.is_empty() && !questions.contains_key("M04_references") {
        questions.insert("M04_references".into(), references.into());
    }
    questions
}

struct Submission {
    questions: Row,
    album: Option<String>,
    artist: Option<String>,
}

fn parse(headers: &HeaderMap, bytes: &Bytes) -> Submission {
    let given = |row: &Row, key: &str| Some(http::text(row, key).to_owned()).filter(|text| !text.is_empty());
    if http::is_json(headers) {
        let payload = http::body(headers, bytes);
        let questions = payload.get("questions").and_then(Value::as_object).cloned().unwrap_or_default();
        return Submission {
            questions: merge_references(questions),
            album: given(&payload, "album_id"),
            artist: given(&payload, "artist_id").or_else(|| given(&payload, "primary_artist_id")),
        };
    }
    let mut form = Row::new();
    for (key, value) in form_urlencoded::parse(bytes) {
        if !form.contains_key(&*key) {
            form.insert(key.into_owned(), value.into_owned().into());
        }
    }
    let (album, artist) =
        (given(&form, "album_id"), given(&form, "primary_artist_id").or_else(|| given(&form, "artist_id")));
    let filled =
        form.into_iter().filter(|(_, value)| value.as_str().is_some_and(|text| !text.trim().is_empty()));
    Submission { questions: merge_references(filled.collect()), album, artist }
}

async fn submit(Ctx(state): Ctx<State>, headers: HeaderMap, bytes: Bytes) -> Reply {
    let submission = parse(&headers, &bytes);
    ok(state.db(move |conn| save(conn, submission)).await?)
}

/// `novo-artista` becomes `Novo Artista`.
fn name_from_id(id: &str) -> String {
    let words = id.split('-').map(|word| {
        let mut chars = word.chars();
        chars.next().map_or(String::new(), |first| {
            first.to_uppercase().chain(chars.flat_map(char::to_lowercase)).collect()
        })
    });
    words.collect::<Vec<_>>().join(" ")
}

fn save(conn: &Connection, submission: Submission) -> Result<Value, Failure> {
    let Submission { questions, album, artist } = submission;
    let errors = briefs::validate(&questions);
    let refuse = |message: &str| {
        Err(Failure::Json(StatusCode::BAD_REQUEST, json!({"error": message, "validation_errors": errors})))
    };
    let text = |key: &str| questions.get(key).and_then(Value::as_str).filter(|text| !text.is_empty());
    let dna = match questions.get("M09_sonicDNA") {
        Some(Value::String(raw)) => serde_json::from_str(raw).ok(),
        Some(value @ Value::Object(_)) => Some(value.clone()),
        _ => None,
    };
    let title = text("R09_title").or_else(|| text("M01_concept"));
    let slug = |title: &str| {
        let slug: String = title
            .chars()
            .take(64)
            .flat_map(|c| if c.is_alphanumeric() { c } else { '-' }.to_lowercase())
            .collect();
        Some(slug.trim_matches('-').to_owned()).filter(|slug| !slug.is_empty())
    };
    let Some(album) = album.or_else(|| title.and_then(slug)) else {
        return refuse("album_id is required OR R09_title (album title) must be non-empty");
    };
    if let Err(error) = Workspace::new(&album) {
        return refuse(&error.to_string());
    }
    let Some(mut artist) = artist else { return refuse("primary_artist_id is required") };
    let runtime: i64 = match questions.get("M07_runtime") {
        Some(Value::String(text)) => text.trim().parse().unwrap_or(0),
        Some(value) => value.as_i64().unwrap_or(0),
        None => 0,
    };

    let tx = sonic_core::db::transaction(conn)?;
    if albums::get_artist(&tx, &artist)?.is_none() {
        let name = text("M08_artist").map_or_else(|| name_from_id(&artist), str::to_owned);
        // Names are unique, so an artist with this name is reused.
        match albums::list_artists(&tx)?.iter().find(|row| row["name"] == name.as_str()) {
            Some(existing) => artist = existing["id"].as_str().unwrap_or_default().to_owned(),
            None => {
                albums::create_artist(&tx, &artist, &name, None, false)?;
            }
        }
    }
    if albums::get_album(&tx, &album)?.is_none() {
        let title = title.map(str::trim).filter(|title| !title.is_empty()).unwrap_or(&album);
        let fields =
            json!({"id": album, "title": title, "primary_artist_id": artist, "runtime_min": runtime});
        albums::create_album(&tx, fields.as_object().unwrap_or(&questions))?;
    }
    let brief = json!({"questions": questions, "sonic_dna": dna, "version": "v1"});
    briefs::upsert(&tx, &album, &brief, dna.as_ref())?;
    tx.commit()?;

    let session = sessions::open_session(conn, &album)?;
    Ok(json!({
        "ok": true,
        "brief_id": album,
        "album_id": album,
        "session_id": session.map(|session| session["id"].clone()),
        "validation_errors": errors,
        "locked_qids": briefs::MANDATORY,
    }))
}

async fn brief(Ctx(state): Ctx<State>, Path(id): Path<String>) -> Reply {
    let find = move |conn: &Connection| match briefs::get(conn, &id)? {
        Some(brief) => Ok(brief),
        None => fail(404, format!("no brief for album {}", compat::repr(&id))),
    };
    ok(state.db(find).await?)
}

async fn list(Ctx(state): Ctx<State>) -> Reply {
    ok(state.db(|conn| Ok(briefs::list(conn)?)).await?)
}
