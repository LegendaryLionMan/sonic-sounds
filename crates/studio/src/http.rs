//! Responses shared by every route: JSON, error pages and files.

use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use sonic_core::{Row, compat, storage};
use std::path::Path;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

/// A finished response, used on both arms of a `Result`.
pub enum Failure {
    Json(StatusCode, Value),
    Page(StatusCode),
    /// 416 with the size of the file.
    Range(u64),
    Internal(anyhow::Error),
}

impl<E: Into<anyhow::Error>> From<E> for Failure {
    fn from(error: E) -> Self {
        Self::Internal(error.into())
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        match self {
            Self::Json(status, body) => reply(status, body),
            Self::Page(status) => page(status),
            Self::Range(size) => {
                let mut response = page(StatusCode::RANGE_NOT_SATISFIABLE);
                set(&mut response, header::CONTENT_RANGE, &format!("bytes */{size}"));
                response
            }
            Self::Internal(error) => {
                log::error!("request failed: {error:#}");
                reply(StatusCode::INTERNAL_SERVER_ERROR, json!({"error": format!("{error:#}")}))
            }
        }
    }
}

pub type Reply = Result<Response, Failure>;

pub fn fail<T>(status: u16, message: impl Into<String>) -> Result<T, Failure> {
    let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    Err(Failure::Json(status, json!({"error": message.into()})))
}

pub fn not_found<T>() -> Result<T, Failure> {
    Err(Failure::Page(StatusCode::NOT_FOUND))
}

/// JSON with sorted keys.
pub fn reply(status: StatusCode, body: impl Into<Value>) -> Response {
    let body = compat::sorted(body.into()).to_string();
    (status, [(header::CONTENT_TYPE, "application/json")], body).into_response()
}

pub fn ok(body: impl Into<Value>) -> Reply {
    Ok(reply(StatusCode::OK, body))
}

pub fn created(body: impl Into<Value>) -> Reply {
    Ok(reply(StatusCode::CREATED, body))
}

pub fn page(status: StatusCode) -> Response {
    let reason = status.canonical_reason().unwrap_or("Error");
    let body = format!(
        "<!doctype html>\n<html lang=\"en\">\n<title>{} {reason}</title>\n<h1>{reason}</h1>\n",
        status.as_u16()
    );
    (status, [(header::CONTENT_TYPE, "text/html; charset=utf-8")], body).into_response()
}

pub fn set(response: &mut Response, name: header::HeaderName, value: &str) {
    if let Ok(value) = HeaderValue::from_str(value) {
        response.headers_mut().insert(name, value);
    }
}

/// JSON object sent with a JSON content type; anything else counts as empty.
pub fn body(headers: &HeaderMap, bytes: &Bytes) -> Row {
    if !is_json(headers) {
        return Row::new();
    }
    match serde_json::from_slice(bytes) {
        Ok(Value::Object(object)) => object,
        _ => Row::new(),
    }
}

pub fn is_json(headers: &HeaderMap) -> bool {
    let kind = headers.get(header::CONTENT_TYPE).and_then(|value| value.to_str().ok()).unwrap_or_default();
    let kind = kind.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    kind == "application/json" || (kind.starts_with("application/") && kind.ends_with("+json"))
}

/// Trimmed text of a field; other types count as empty.
pub fn text<'a>(row: &'a Row, key: &str) -> &'a str {
    row.get(key).and_then(Value::as_str).unwrap_or_default().trim()
}

pub struct FileOptions<'a> {
    pub mime: Option<&'a str>,
    pub cache: &'a str,
    pub download: bool,
}

pub const REVALIDATE: &str = "no-cache";
pub const HALF_DAY: &str = "public, max-age=43200";

impl Default for FileOptions<'_> {
    fn default() -> Self {
        Self { mime: None, cache: HALF_DAY, download: false }
    }
}

/// Inclusive byte range for one `Range` header. `Err` means 416.
pub fn parse_range(value: &str, size: u64) -> Result<(u64, u64), ()> {
    let (unit, spec) = value.split_once('=').ok_or(())?;
    let (first, last) = spec.split_once('-').ok_or(())?;
    if !unit.trim().eq_ignore_ascii_case("bytes") || size == 0 {
        return Err(());
    }
    let number = |text: &str| {
        let text = text.trim();
        if text.bytes().all(|b| b.is_ascii_digit()) { text.parse::<u64>().map_err(drop) } else { Err(()) }
    };
    if first.trim().is_empty() {
        return match number(last)? {
            0 => Err(()),
            wanted => Ok((size.saturating_sub(wanted), size - 1)),
        };
    }
    let first = number(first)?;
    let last = if last.trim().is_empty() { size - 1 } else { number(last)?.min(size - 1) };
    if first > last { Err(()) } else { Ok((first, last)) }
}

/// Streams a file. Only the requested bytes are read, never the whole file.
pub async fn file(method: &Method, headers: &HeaderMap, path: &Path, options: FileOptions<'_>) -> Reply {
    let mut file = tokio::fs::File::open(path).await?;
    let meta = file.metadata().await?;
    let (size, modified) = (meta.len(), meta.modified()?);
    let stamp = modified.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let etag = format!("\"{:x}-{:x}\"", stamp.as_nanos(), size);
    let date = httpdate::fmt_http_date(modified);
    let get = |name: header::HeaderName| headers.get(name).and_then(|value| value.to_str().ok());

    let unchanged = match get(header::IF_NONE_MATCH) {
        Some(tags) => tags.split(',').any(|tag| {
            matches!(tag.trim().trim_start_matches("W/"), "*") || tag.trim().trim_start_matches("W/") == etag
        }),
        None => get(header::IF_MODIFIED_SINCE)
            .and_then(|value| httpdate::parse_http_date(value).ok())
            .and_then(|since| since.duration_since(std::time::UNIX_EPOCH).ok())
            .is_some_and(|since| stamp.as_secs() <= since.as_secs()),
    };
    let mut response = if unchanged {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        // `If-Range` with another version means: send the whole file.
        let fresh = get(header::IF_RANGE).is_none_or(|value| value == etag || value == date);
        let range = match get(header::RANGE).filter(|_| fresh) {
            Some(value) => Some(parse_range(value, size).map_err(|()| Failure::Range(size))?),
            None => None,
        };
        let (first, length) = range.map_or((0, size), |(first, last)| (first, last - first + 1));
        let body = if method == Method::HEAD {
            Body::empty()
        } else {
            file.seek(std::io::SeekFrom::Start(first)).await?;
            Body::from_stream(ReaderStream::with_capacity(file.take(length), 64 * 1024))
        };
        let mut response = body.into_response();
        if let Some((first, last)) = range {
            *response.status_mut() = StatusCode::PARTIAL_CONTENT;
            set(&mut response, header::CONTENT_RANGE, &format!("bytes {first}-{last}/{size}"));
        }
        set(&mut response, header::CONTENT_LENGTH, &length.to_string());
        set(&mut response, header::CONTENT_TYPE, options.mime.unwrap_or_else(|| storage::mime(path)));
        set(&mut response, header::ACCEPT_RANGES, "bytes");
        response
    };
    set(&mut response, header::ETAG, &etag);
    set(&mut response, header::LAST_MODIFIED, &date);
    set(&mut response, header::CACHE_CONTROL, options.cache);
    if options.download {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let value = if name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)) {
            format!("attachment; filename={name}")
        } else {
            let encoded: String = name
                .bytes()
                .map(|b| {
                    if b.is_ascii_alphanumeric() || b"-_.".contains(&b) {
                        (b as char).to_string()
                    } else {
                        format!("%{b:02X}")
                    }
                })
                .collect();
            format!("attachment; filename*=UTF-8''{encoded}")
        };
        set(&mut response, header::CONTENT_DISPOSITION, &value);
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::parse_range;

    #[test]
    fn ranges() {
        for (value, expected) in [
            ("bytes=0-99", Ok((0, 99))),
            ("bytes=100-", Ok((100, 999))),
            ("bytes=-50", Ok((950, 999))),
            ("bytes=-5000", Ok((0, 999))),
            ("bytes=999-999", Ok((999, 999))),
            ("bytes=500-9999", Ok((500, 999))),
            ("Bytes = 0-9", Ok((0, 9))),
            ("bytes=1000-", Err(())),
            ("bytes=-0", Err(())),
            ("bytes=5-2", Err(())),
            ("bytes=0-1,4-5", Err(())),
            ("bytes=a-b", Err(())),
            ("bytes=+1-2", Err(())),
            ("items=0-5", Err(())),
            ("bytes", Err(())),
        ] {
            assert_eq!(parse_range(value, 1000), expected, "{value}");
        }
        assert_eq!(parse_range("bytes=0-", 0), Err(()));
    }
}
