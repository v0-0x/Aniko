//! Who may ask the server for something.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::backend::Backend;
use crate::share::is_at_home;

/// Refuses who isn't at home, and pages of other sites.
pub async fn check(
    State(backend): State<Arc<Backend>>,
    ConnectInfo(from): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    let ip = from.ip().to_canonical();
    let is_allowed = ip.is_loopback()
        || is_at_home(ip) && {
            let settings = backend.settings();
            settings.server.allow_lan || settings.sharing.enabled
        };
    let site = request.headers().get("sec-fetch-site");
    let is_foreign = site.is_some_and(|site| site == "cross-site" || site == "same-site");
    if !is_allowed || is_foreign {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(request).await
}
