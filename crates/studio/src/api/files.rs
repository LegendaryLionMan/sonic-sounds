//! Health, the interface files, covers, assets and audio.

use super::State;
use crate::http::{self, FileOptions, Reply, not_found, ok};
use axum::Router;
use axum::extract::{Path, State as Ctx};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sonic_core::storage::Workspace;
use sonic_core::{compat, db, mmx, paths};
use std::path::{self, PathBuf};

pub fn routes() -> Router<State> {
    Router::new()
        .route("/", get(index))
        .route("/api/health", get(health))
        .route("/api/mmx/status", get(mmx_status))
        .route("/api/debug/identity", get(identity))
        .route("/site/state.json", get(state_json))
        .route("/.meta/state.json", get(state_json))
        .route("/favicon.ico", get(favicon))
        .route("/site/{*path}", get(site))
        .route("/assets/{*path}", get(assets))
        .route("/api/albums/{id}/cover", get(cover))
        .route("/api/assets/{id}", get(asset))
        .route("/api/audio/{id}", get(audio))
}

async fn index() -> Response {
    (StatusCode::FOUND, [(header::LOCATION, "/site/workspace.html")]).into_response()
}

async fn health(Ctx(state): Ctx<State>) -> Reply {
    let counts = state.db(|conn| Ok(db::queries::global_status(conn)?)).await?;
    let cmd = mmx::resolve_cmd();
    let found = path::Path::new(&cmd).exists() || paths::which(&cmd).is_some();
    ok(json!({
        "status": "ok",
        "timestamp": db::now().replace(' ', "T") + "Z",
        "subsystems": {
            "db": "ok",
            "http": "ok",
            "static": if interface_ready() { "ok" } else { "interface not built" },
            "audio": "ok (range support)",
            "build_runner": "ok",
            "sweepers": "ok",
            "mmx": if found { "ok" } else { "not found" },
        },
        "counts": counts,
    }))
}

/// Whether the WebAssembly part of the interface was built.
pub fn interface_ready() -> bool {
    paths::site_dir().join("wasm").join("sonic_web_bg.wasm").is_file()
}

async fn mmx_status() -> Reply {
    ok(tokio::task::spawn_blocking(mmx::doctor).await?)
}

/// Lets a test prove that this daemon serves the tree it is reading.
async fn identity(Ctx(state): Ctx<State>) -> Reply {
    let site = paths::site_dir();
    let parts: Vec<_> =
        ["themes.css", "header-player.css", "albums.html", "intake.html", "album.html", "workspace.html"]
            .iter()
            .map(|name| match std::fs::metadata(site.join(name)) {
                Ok(meta) => {
                    let time =
                        meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
                    format!("{name}:{}:{}", meta.len(), time.unwrap_or_default().as_secs())
                }
                Err(_) => format!("{name}:MISSING"),
            })
            .collect();
    let hash: String = Sha256::digest(parts.join("|")).iter().take(8).map(|b| format!("{b:02x}")).collect();
    ok(json!({
        "proj_root": paths::root().to_string_lossy(),
        "site_dir": site.to_string_lossy(),
        "db_path": state.db.to_string_lossy(),
        "tree_fingerprint": hash,
        "pid": std::process::id(),
        "cwd": std::env::current_dir()?.to_string_lossy(),
    }))
}

async fn state_json(method: Method, headers: HeaderMap) -> Reply {
    for path in [paths::site_dir().join("state.json"), paths::meta_dir().join("state.json")] {
        if path.is_file() {
            return http::file(&method, &headers, &path, FileOptions::default()).await;
        }
    }
    let empty = json!({"schema": "v1", "note": "default empty state; replace by writing .meta/state.json", "albums": {}});
    let mut response = http::reply(StatusCode::OK, empty);
    http::set(&mut response, header::CACHE_CONTROL, http::REVALIDATE);
    Ok(response)
}

/// Transparent 1×1 icon, so that browsers do not log a missing file.
async fn favicon() -> Response {
    let mut icon = b"\x00\x00\x01\x00\x01\x00\x01\x01\x00\x00\x01\x00\x18\x00\x30\x00\x00\x00\x16\x00\x00\x00\x28\x00\x00\x00\x01\x00\x00\x00\x02\x00\x00\x00\x01\x00\x18\x00".to_vec();
    icon.resize(66, 0);
    ([(header::CONTENT_TYPE, "image/x-icon"), (header::CACHE_CONTROL, "public, max-age=86400")], icon)
        .into_response()
}

/// Joins a request path to `root` without ever leaving it.
fn contained(root: &path::Path, request: &str) -> Result<PathBuf, StatusCode> {
    if request.contains('\0') {
        return Err(StatusCode::BAD_REQUEST);
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in request.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop().ok_or(StatusCode::FORBIDDEN)?;
            }
            part if part.contains(['\\', ':']) => return Err(StatusCode::FORBIDDEN),
            part => parts.push(part),
        }
    }
    let mut target = root.to_path_buf();
    target.extend(parts);
    if request.ends_with('/') {
        target.push("studio.html");
    }
    // Links are followed here, so one that points elsewhere is refused.
    match (target.canonicalize(), root.canonicalize()) {
        (Ok(real), Ok(root)) if !real.starts_with(&root) => Err(StatusCode::FORBIDDEN),
        (Ok(real), Ok(_)) if real.is_file() => Ok(target),
        _ => Err(StatusCode::NOT_FOUND),
    }
}

async fn serve(root: PathBuf, path: &str, method: &Method, headers: &HeaderMap) -> Reply {
    match contained(&root, path) {
        Ok(target) => {
            let options = FileOptions { cache: http::REVALIDATE, ..Default::default() };
            http::file(method, headers, &target, options).await
        }
        Err(status) => Ok(http::page(status)),
    }
}

async fn site(Path(path): Path<String>, method: Method, headers: HeaderMap) -> Reply {
    serve(paths::site_dir(), &path, &method, &headers).await
}

async fn assets(Path(path): Path<String>, method: Method, headers: HeaderMap) -> Reply {
    serve(paths::assets_dir(), &path, &method, &headers).await
}

/// File of an album: its workspace and vault first, then the project folder.
fn locate(album: &str, reference: &str, folders: &[&str]) -> Option<PathBuf> {
    let reference = Some(reference).filter(|reference| !reference.is_empty())?;
    let found = Workspace::new(album).ok()?.resolve(reference, folders).ok()?;
    found.or_else(|| {
        let rel = sonic_core::storage::safe_rel_path(reference).ok()?;
        let name = rel.file_name()?.to_owned();
        let folder = folders.first().copied().filter(|folder| !folder.contains(['/', '\\', '.', ':']))?;
        // Only media is served from here, never the project's own files.
        [paths::root().join(&rel), paths::root().join(folder).join(name)].into_iter().find(|path| {
            let mime = sonic_core::storage::mime(path);
            path.is_file() && ["image/", "audio/", "video/"].iter().any(|kind| mime.starts_with(kind))
        })
    })
}

fn placeholder() -> Response {
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x06\x00\x00\x00\x1f\x15\xc4\x89\x00\x00\x00\rIDATx\x9cc\xf8\xff\xff?\x00\x05\xfe\x02\xfe\xa7\x35\x81\x84\x00\x00\x00\x00IEND\xaeB`\x82";
    ([(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, "public, max-age=3600")], PNG)
        .into_response()
}

async fn cover(Ctx(state): Ctx<State>, Path(id): Path<String>, method: Method, headers: HeaderMap) -> Reply {
    let found = state
        .db(move |conn| {
            let Some(album) = db::albums::get_album(conn, &id)? else { return Ok(None) };
            let path = album["cover_path"].as_str().unwrap_or_default();
            Ok(Some(locate(&id, path, &["cover-art", "merch"])))
        })
        .await?;
    match found {
        None => not_found(),
        Some(Some(path)) => http::file(&method, &headers, &path, FileOptions::default()).await,
        Some(None) => Ok(placeholder()),
    }
}

async fn asset(Ctx(state): Ctx<State>, Path(id): Path<String>, method: Method, headers: HeaderMap) -> Reply {
    let found = state
        .db(move |conn| {
            let mut parts = id.splitn(3, ':');
            let (Some(album), Some(kind), Some(_)) = (parts.next(), parts.next(), parts.next()) else {
                return Ok(None);
            };
            let row = db::row(conn, "SELECT path FROM assets WHERE id = ?", [&id])?;
            Ok(row.and_then(|row| locate(album, row["path"].as_str()?, &[kind])))
        })
        .await?;
    match found {
        Some(path) => http::file(&method, &headers, &path, FileOptions::default()).await,
        None => not_found(),
    }
}

async fn audio(Ctx(state): Ctx<State>, Path(id): Path<String>, method: Method, headers: HeaderMap) -> Reply {
    let found = state
        .db(move |conn| {
            let track = db::albums::get_track(conn, &id)?;
            Ok(track.and_then(|track| {
                locate(track["album_id"].as_str()?, track["mp3_path"].as_str()?, &["music"])
            }))
        })
        .await?;
    match found {
        Some(path) => {
            let options = FileOptions { mime: Some("audio/mpeg"), ..Default::default() };
            http::file(&method, &headers, &path, options).await
        }
        None => not_found(),
    }
}

/// Message for an identifier that is not in the database.
pub fn unknown(what: &str, value: &Value) -> String {
    let shown = value.as_str().map_or_else(|| value.to_string(), compat::repr);
    format!("unknown {what}: {shown}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_stay_inside_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let site = dir.path().join("site");
        std::fs::create_dir_all(site.join("css")).unwrap();
        std::fs::write(site.join("css/a.css"), "x").unwrap();
        std::fs::write(dir.path().join("secret"), "x").unwrap();
        let status = |path: &str| contained(&site, path).map(|_| ()).map_err(|status| status.as_u16());
        assert_eq!(status("css/a.css"), Ok(()));
        assert_eq!(status("css/../css/a.css"), Ok(()));
        for (path, code) in [
            ("../secret", 403),
            ("css/../../secret", 403),
            ("..\\secret", 403),
            ("C:/x", 403),
            ("a\0", 400),
            ("css", 404),
            ("css/", 404),
            ("nope", 404),
        ] {
            assert_eq!(status(path), Err(code), "{path:?}");
        }
    }
}
