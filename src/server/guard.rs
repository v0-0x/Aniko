//! Who may ask the server for something.
//!
//! - Other devices at home only for what's shared with them: `share` has them
//!   prove who they are.
//! - The page, and everything it asks for, only the app for Android, on the
//!   same device: its other apps are strangers, which don't have the key.
//! - Only under the names this computer goes by: another site's own name,
//!   pointed at this computer, doesn't lead here (DNS rebinding).
//! - No other site's page, neither to read nor to change something.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::extract::{ConnectInfo, Request, State};
use axum::http;
use axum::http::header::{
    CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, COOKIE, HOST, HeaderName, ORIGIN,
    REFERRER_POLICY, X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use super::Page;
use super::home::own_name;
use super::keys::is_same;
use crate::backend::Backend;

/// What shows the page's key, of who can say it so: the app's player, and what
/// Sabiko starts.
pub const KEY: &str = "x-sabiko-key";

/// Where the app keeps the same for its page.
const KEY_COOKIE: &str = "sabiko_app";

/// Other computers' Sabiko: they prove who they are themselves.
const PEERS: &str = "/api/peer/";

const API_POLICY: &str = "sandbox; default-src 'none'";
/// Pictures may come from where they are when they can't be kept here.
const PAGE_POLICY: &str = "default-src 'self'; img-src 'self' https: data: blob:; \
    media-src 'self' blob:; font-src 'self' blob:; style-src 'self' 'unsafe-inline'; \
    object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'";

/// Why something isn't answered.
#[derive(Debug, PartialEq, Eq)]
enum Refusal {
    Stranger,
    Host,
    OtherSite,
}

/// The part of a request that says who asks.
struct Asked<'a> {
    from: IpAddr,
    method: &'a Method,
    uri: &'a Uri,
    headers: &'a HeaderMap,
}

impl Asked<'_> {
    fn header(&self, name: impl http::header::AsHeaderName) -> &str {
        let value = self.headers.get(name);
        value.and_then(|v| v.to_str().ok()).unwrap_or("")
    }

    fn is_api(&self) -> bool {
        self.uri.path().starts_with("/api/")
    }

    /// Whether it's for another computer's Sabiko, and not for the page.
    fn is_peers(&self) -> bool {
        self.uri.path().starts_with(PEERS)
    }

    /// Whether another site's page asks. Links to the page itself are fine.
    fn is_from_other_site(&self) -> bool {
        let site = self.header("sec-fetch-site");
        if self.is_api() && matches!(site, "cross-site" | "same-site") {
            return true;
        }
        if matches!(*self.method, Method::GET | Method::HEAD | Method::OPTIONS) {
            return false;
        }
        let (origin, host) = (self.header(ORIGIN), self.header(HOST));
        let is_own = ["http://", "https://"]
            .iter()
            .any(|scheme| origin.strip_prefix(scheme) == Some(host));
        if self.headers.contains_key(ORIGIN) && !is_own {
            return true;
        }
        // An old browser says neither, and lets any page send a form. Another
        // computer's Sabiko sends files too, and proves that it's one.
        !self.is_peers() && !is_json(self.headers) && !matches!(site, "same-origin" | "none")
    }

    fn cookie(&self, name: &str) -> Option<&str> {
        let cookies = self.header(COOKIE).split(';');
        let mut cookies = cookies.filter_map(|c| c.trim().split_once('='));
        cookies.find(|(n, _)| *n == name).map(|(_, value)| value)
    }

    fn has(&self, key: &str) -> bool {
        is_same(self.header(KEY), key)
            || (self.cookie(KEY_COOKIE)).is_some_and(|shown| is_same(shown, key))
    }

    /// `page` is there if the page is served.
    fn check(&self, page: Option<&Page>) -> Result<(), Refusal> {
        if !is_own_host(self.header(HOST), own_name()) {
            return Err(Refusal::Host);
        }
        if self.is_from_other_site() {
            return Err(Refusal::OtherSite);
        }
        if self.is_peers() {
            return Ok(());
        }
        let may_see = |page: &Page| page.key.as_deref().is_none_or(|key| self.has(key));
        if self.from.is_loopback() && page.is_some_and(may_see) {
            return Ok(());
        }
        Err(Refusal::Stranger)
    }
}

pub fn is_json(headers: &HeaderMap) -> bool {
    let kind = headers.get(CONTENT_TYPE).and_then(|v| v.to_str().ok());
    let kind = kind.and_then(|k| k.split(';').next()).unwrap_or("");
    kind.trim().eq_ignore_ascii_case("application/json")
}

/// Whether a request's host is an address, or a name this computer has at
/// home or in the user's own private network.
fn is_own_host(host: &str, own_name: &str) -> bool {
    let host = host.to_lowercase();
    let name = match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => &host,
    };
    let bare = name.strip_prefix('[').and_then(|n| n.strip_suffix(']'));
    let name = bare.unwrap_or(name).trim_end_matches('.');
    if name == "localhost" || name.parse::<IpAddr>().is_ok() {
        return true;
    }
    let (first, rest) = name.split_once('.').unwrap_or((name, ""));
    let homes = [
        "",
        "local",
        "lan",
        "home",
        "internal",
        "home.arpa",
        "localdomain",
    ];
    let is_tailnet = rest.ends_with(".ts.net") && rest.matches('.').count() == 2;
    !own_name.is_empty() && first == own_name && (homes.contains(&rest) || is_tailnet)
}

/// Answers only those who may ask.
pub async fn check(
    State(backend): State<Arc<Backend>>,
    ConnectInfo(from): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    let asked = Asked {
        from: from.ip().to_canonical(),
        method: request.method(),
        uri: request.uri(),
        headers: request.headers(),
    };
    let is_api = asked.is_api();
    let mut response = match asked.check(backend.server.page()) {
        Ok(()) => next.run(request).await,
        Err(refusal) => refusal.into_response(),
    };
    let headers = response.headers_mut();
    let mut say = |name: HeaderName, value| {
        if !headers.contains_key(&name) {
            headers.insert(name, HeaderValue::from_static(value));
        }
    };
    say(X_CONTENT_TYPE_OPTIONS, "nosniff");
    say(REFERRER_POLICY, "no-referrer");
    if is_api {
        // Never a page of its own, whatever's in it.
        say(CONTENT_SECURITY_POLICY, API_POLICY);
        say(CACHE_CONTROL, "no-store");
    } else {
        say(CONTENT_SECURITY_POLICY, PAGE_POLICY);
        say(X_FRAME_OPTIONS, "DENY");
    }
    response
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        let text = match self {
            Self::Stranger => "Only Aniko's own apps get an answer here.",
            Self::Host => "This isn't a name of this computer.",
            Self::OtherSite => "Other sites can't use Aniko.",
        };
        (StatusCode::FORBIDDEN, text).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: &str = "127.0.0.1";
    const HOME: &str = "192.168.1.4";

    /// What comes of a request with these headers.
    fn check(
        page: Option<&Page>,
        from: &str,
        method: Method,
        path: &str,
        headers: &[(&'static str, &str)],
    ) -> Result<(), Refusal> {
        let mut map = HeaderMap::new();
        map.insert(HOST, HeaderValue::from_static("192.168.1.2:43311"));
        for (name, value) in headers {
            map.insert(*name, value.parse().unwrap());
        }
        let asked = Asked {
            from: from.parse().unwrap(),
            method: &method,
            uri: &path.parse().unwrap(),
            headers: &map,
        };
        asked.check(page)
    }

    fn page(key: Option<&str>) -> Page {
        Page {
            port: None,
            key: key.map(str::to_owned),
        }
    }

    #[test]
    fn has_no_page_on_a_computer() {
        for from in [HERE, HOME, "8.8.8.8"] {
            for path in ["/", "/app.js", "/api/status", "/api/peer", "/api/peers"] {
                let answer = check(None, from, Method::GET, path, &[]);
                assert_eq!(answer, Err(Refusal::Stranger), "{path} for {from}");
            }
            // Those have more to prove.
            assert_eq!(
                check(None, from, Method::GET, "/api/peer/files", &[]),
                Ok(())
            );
        }
    }

    #[test]
    fn shows_the_page_to_who_has_the_key() {
        let page = page(Some("known"));
        let get = |from, headers: &[(&'static str, &str)]| {
            let get = |path| check(Some(&page), from, Method::GET, path, headers);
            assert_eq!(get("/"), get("/api/status"));
            get("/")
        };
        let stranger = Err(Refusal::Stranger);
        assert_eq!(get(HERE, &[]), stranger);
        assert_eq!(get(HERE, &[(KEY, "guess")]), stranger);
        assert_eq!(get(HERE, &[(KEY, "")]), stranger);
        assert_eq!(get(HERE, &[("cookie", "sabiko_app=guess")]), stranger);
        assert_eq!(get(HERE, &[(KEY, "known")]), Ok(()));
        let cookie = [("cookie", "a=b; sabiko_app=known")];
        assert_eq!(get(HERE, &cookie), Ok(()));
        // It's for this device alone.
        assert_eq!(get(HOME, &[(KEY, "known")]), stranger);
        assert_eq!(get(HOME, &cookie), stranger);
    }

    #[test]
    fn refuses_other_sites() {
        let page = page(None);
        let ask = |method, path, headers: &[(&'static str, &str)]| {
            check(Some(&page), HERE, method, path, headers)
        };
        let json = ("content-type", "application/json");
        let other = Err(Refusal::OtherSite);
        for site in ["cross-site", "same-site"] {
            let headers = [("sec-fetch-site", site)];
            assert_eq!(ask(Method::GET, "/api/status", &headers), other);
            assert!(ask(Method::GET, "/", &headers).is_ok());
        }
        let post = |headers: &[(&'static str, &str)]| ask(Method::POST, "/api/scan", headers);
        assert!(post(&[json, ("origin", "http://192.168.1.2:43311")]).is_ok());
        assert_eq!(post(&[json, ("origin", "https://evil.example")]), other);
        assert_eq!(post(&[json, ("origin", "null")]), other);
        assert!(post(&[json]).is_ok());
        assert_eq!(post(&[]), other);
        assert_eq!(post(&[("content-type", "text/plain")]), other);
        assert!(post(&[("sec-fetch-site", "same-origin")]).is_ok());
        let elsewhere = [("host", "evil.example:43311")];
        assert_eq!(ask(Method::GET, "/", &elsewhere), Err(Refusal::Host));
        // Another computer's pieces of a file.
        let upload = |headers| ask(Method::POST, "/api/peer/upload", headers);
        assert!(upload(&[]).is_ok());
        assert_eq!(upload(&[("origin", "https://evil.example")]), other);
        assert_eq!(upload(&elsewhere), Err(Refusal::Host));
    }

    #[test]
    fn knows_its_own_names() {
        for host in [
            "localhost:43311",
            "127.0.0.1:43311",
            "[::1]:43311",
            "[fe80::1]",
            "desk",
            "Desk.local:43311",
            "desk.home.arpa.",
            "desk.tail1234.ts.net",
        ] {
            assert!(is_own_host(host, "desk"), "{host}");
        }
        for host in [
            "",
            "evil.example",
            "desk.evil.example",
            "desk.local.evil.example",
            "a.desk.local",
            "localhost.evil.example",
            "desk.a.b.ts.net",
        ] {
            assert!(!is_own_host(host, "desk"), "{host}");
        }
        assert!(!is_own_host("evil", ""));
    }
}
