//! Who may ask the server for something.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::backend::Backend;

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

/// Whether it's an address no one on the internet has.
fn is_at_home(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private() || ip.is_loopback() || ip.is_link_local(),
        IpAddr::V6(ip) => ip.is_unique_local() || ip.is_loopback() || ip.is_unicast_link_local(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_who_is_at_home() {
        for ip in ["192.168.1.4", "10.0.0.2", "172.20.1.1", "fd00::1", "::1"] {
            assert!(is_at_home(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "172.32.0.1", "2001:db8::1"] {
            assert!(!is_at_home(ip.parse().unwrap()), "{ip}");
        }
    }
}
