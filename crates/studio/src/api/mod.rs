//! HTTP routes. Each handler opens its own database connection on a worker
//! thread and closes it before the response is sent.

mod albums;
mod build;
mod decisions;
mod events;
mod files;
mod intake;
mod sessions;

pub use files::interface_ready;

use crate::http::{Failure, page, set};
use axum::Router;
use axum::extract::{DefaultBodyLimit, Request};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::Response;
use sonic_core::db::Connection;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone)]
pub struct State {
    pub db: PathBuf,
    pub mmx: Arc<sonic_core::mmx::Client>,
}

impl State {
    /// Runs blocking work with a fresh connection.
    pub async fn db<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Connection) -> Result<T, Failure> + Send + 'static,
    ) -> Result<T, Failure> {
        let path = self.db.clone();
        tokio::task::spawn_blocking(move || work(&sonic_core::db::open(&path)?)).await?
    }
}

/// Scripts and WebAssembly come only from this daemon. Pages load their fonts from Google Fonts.
const POLICY: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; \
    style-src 'self' 'unsafe-inline' https://fonts.googleapis.com; font-src 'self' https://fonts.gstatic.com; \
    img-src 'self' data: blob:; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

/// Refuses other websites open in the same browser. They could reach the daemon
/// with a form, or through a name that resolves to this computer.
fn is_own(request: &Request) -> bool {
    let text = |name| request.headers().get(name).map(|value| value.to_str().unwrap_or_default());
    let host = text(header::HOST).unwrap_or("localhost");
    let name = match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    };
    let local = name.eq_ignore_ascii_case("localhost")
        || name.trim_matches(['[', ']']).parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
    let origin = text(header::ORIGIN).filter(|_| !request.method().is_safe());
    local && origin.is_none_or(|origin| origin.strip_prefix("http://") == Some(host))
}

async fn harden(request: Request, next: Next) -> Response {
    let own = is_own(&request);
    let mut response = if own { next.run(request).await } else { page(StatusCode::FORBIDDEN) };
    if response.status() == StatusCode::METHOD_NOT_ALLOWED {
        let allow = response.headers().get(header::ALLOW).cloned();
        response = page(StatusCode::METHOD_NOT_ALLOWED);
        if let Some(allow) = allow {
            response.headers_mut().insert(header::ALLOW, allow);
        }
    }
    set(&mut response, header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    set(&mut response, header::REFERRER_POLICY, "same-origin");
    set(&mut response, header::CONTENT_SECURITY_POLICY, POLICY);
    set(&mut response, header::X_FRAME_OPTIONS, "DENY");
    set(&mut response, header::SERVER, "sonic-sounds");
    response
}

pub fn router(state: State) -> Router {
    Router::new()
        .merge(files::routes())
        .merge(albums::routes())
        .merge(sessions::routes())
        .merge(events::routes())
        .merge(decisions::routes())
        .merge(build::routes())
        .merge(intake::routes())
        .fallback(async || page(StatusCode::NOT_FOUND))
        .layer(DefaultBodyLimit::max(16 * 1024 * 1024))
        .layer(middleware::from_fn(harden))
        .with_state(state)
}
