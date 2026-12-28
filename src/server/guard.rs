//! Who may ask the server for something.
//!
//! - Nobody on the internet, and other devices at home only if the settings
//!   let them.
//! - Whoever may, also at this computer, only once they gave the password if
//!   there's one: others may have an account on it too.
//! - Only under the names this computer goes by: another site's own name,
//!   pointed at this computer, doesn't lead here (DNS rebinding).
//! - No other site's page, neither to read nor to change something.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, COOKIE, HOST, HeaderName, ORIGIN,
    REFERRER_POLICY, X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Response};
use axum::{Json, http};
use serde_json::json;

use super::home::{is_at_home, own_name};
use super::login;
use crate::backend::Backend;
use crate::settings::Settings;

/// What a program Sabiko started shows, to read what it's told to.
pub const OWN_KEY: &str = "x-sabiko-key";

/// Where the app for Android keeps the same, for its page.
const KEY_COOKIE: &str = "sabiko_app";

/// Where devices give the password.
pub const LOGIN: &str = "/api/login";

/// Other computers' Sabiko: they prove who they are themselves.
const PEERS: &str = "/api/peer/";

const API_POLICY: &str = "sandbox; default-src 'none'";
/// Pictures may come from where they are when they can't be kept here.
const PAGE_POLICY: &str = "default-src 'self'; img-src 'self' https: data: blob:; \
    media-src 'self' blob:; font-src 'self' blob:; style-src 'self' 'unsafe-inline'; \
    object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'";

/// Who asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Caller {
    /// Someone at this computer.
    Here(IpAddr),
    /// Another device at home: it can't change how this computer is set up.
    Home(IpAddr),
}

impl Caller {
    pub fn is_here(self) -> bool {
        matches!(self, Self::Here(_))
    }

    pub fn ip(self) -> IpAddr {
        let (Self::Here(ip) | Self::Home(ip)) = self;
        ip
    }
}

/// Why something isn't answered.
#[derive(Debug, PartialEq, Eq)]
enum Refusal {
    Stranger,
    Host,
    OtherSite,
    PageOff,
    Password,
}

/// The part of a request that says who asks.
struct Asked<'a> {
    from: IpAddr,
    method: &'a Method,
    uri: &'a Uri,
    headers: &'a HeaderMap,
    /// That this computer's other programs are strangers too.
    needs_key: bool,
}

impl Asked<'_> {
    fn header(&self, name: impl http::header::AsHeaderName) -> &str {
        let value = self.headers.get(name);
        value.and_then(|v| v.to_str().ok()).unwrap_or("")
    }

    fn is_api(&self) -> bool {
        self.uri.path().starts_with("/api/")
    }

    /// Whether something on this computer passes it on for someone else.
    fn is_forwarded(&self) -> bool {
        [
            "x-forwarded-for",
            "forwarded",
            "x-real-ip",
            "cf-connecting-ip",
            "tailscale-user-login",
        ]
        .iter()
        .any(|name| self.headers.contains_key(*name))
    }

    fn caller(&self, settings: &Settings) -> Result<Caller, Refusal> {
        let is_local = self.from.is_loopback();
        if is_local && !self.is_forwarded() && !self.needs_key {
            return Ok(Caller::Here(self.from));
        }
        let is_open = settings.server.allow_lan
            || settings.sharing.enabled && self.uri.path().starts_with(PEERS);
        let is_near = is_local && !self.needs_key || is_at_home(self.from);
        if is_open && is_near {
            return Ok(Caller::Home(self.from));
        }
        Err(Refusal::Stranger)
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
        let is_proven = self.uri.path().starts_with(PEERS);
        !is_proven && !is_json(self.headers) && !matches!(site, "same-origin" | "none")
    }

    fn cookie(&self, name: &str) -> Option<&str> {
        let cookies = self.header(COOKIE).split(';');
        let mut cookies = cookies.filter_map(|c| c.trim().split_once('='));
        cookies.find(|(n, _)| *n == name).map(|(_, value)| value)
    }

    /// `session` is what those who gave the password have.
    fn check(&self, settings: &Settings, session: Option<&str>) -> Result<Caller, Refusal> {
        let caller = self.caller(settings)?;
        if !is_own_host(self.header(HOST), own_name()) {
            return Err(Refusal::Host);
        }
        if self.is_from_other_site() {
            return Err(Refusal::OtherSite);
        }
        if self.uri.path().starts_with(PEERS) {
            return Ok(caller);
        }
        if !settings.server.web_ui {
            return Err(Refusal::PageOff);
        }
        let is_known = || {
            let shown = self.cookie(login::COOKIE);
            session.is_some_and(|s| shown.is_some_and(|c| login::is_same(c, s)))
        };
        let needs_password = !settings.server.password.is_empty();
        // The page itself has nothing to hide, and asks for the password.
        let is_open = !self.is_api() || self.uri.path() == LOGIN;
        if needs_password && !is_open && !is_known() {
            return Err(Refusal::Password);
        }
        Ok(caller)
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
    mut request: Request,
    next: Next,
) -> Response {
    let asked = Asked {
        from: from.ip().to_canonical(),
        method: request.method(),
        uri: request.uri(),
        headers: request.headers(),
        needs_key: backend.server.needs_key(),
    };
    let is_api = asked.is_api();
    let server = &backend.server;
    let is_ours = server.is_own_key(asked.header(OWN_KEY))
        || !asked.is_from_other_site()
            && asked
                .cookie(KEY_COOKIE)
                .is_some_and(|c| server.is_own_key(c));
    let checked = if asked.from.is_loopback() && is_ours {
        Ok(Caller::Here(asked.from))
    } else {
        let settings = server.settings(&backend);
        let session = backend.server.session(&backend);
        asked.check(&settings, session.as_deref())
    };
    let mut response = match checked {
        Ok(caller) => {
            request.extensions_mut().insert(caller);
            next.run(request).await
        }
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
        let refused = |text: &'static str| (StatusCode::FORBIDDEN, text).into_response();
        match self {
            Self::Stranger => {
                refused("Aniko only answers this computer and, if it's set to, your home network.")
            }
            Self::Host => refused("This isn't a name of this computer."),
            Self::OtherSite => refused("Other sites can't use Aniko."),
            Self::PageOff => {
                let page = Html(include_str!("page/off.html"));
                (StatusCode::FORBIDDEN, page).into_response()
            }
            Self::Password => {
                let answer = json!({"error": "This needs the password.", "needsPassword": true});
                (StatusCode::UNAUTHORIZED, Json(answer)).into_response()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: &str = "192.168.1.4";

    /// What comes of a request with these headers.
    fn check(
        change: impl Fn(&mut Settings),
        from: &str,
        method: Method,
        path: &str,
        headers: &[(&'static str, &str)],
    ) -> Result<Caller, Refusal> {
        let mut settings = Settings::default();
        settings.server.web_ui = true;
        change(&mut settings);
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
            needs_key: false,
        };
        asked.check(&settings, Some("known"))
    }

    fn open(settings: &mut Settings) {
        settings.server.allow_lan = true;
    }

    #[test]
    fn answers_only_the_home() {
        let get = |change: fn(&mut Settings), from, headers| {
            check(change, from, Method::GET, "/api/status", headers)
        };
        let here = Caller::Here("127.0.0.1".parse().unwrap());
        let closed = |_: &mut Settings| {};
        assert_eq!(get(closed, "127.0.0.1", &[]), Ok(here));
        assert_eq!(get(closed, HOME, &[]), Err(Refusal::Stranger));
        assert!(get(open, HOME, &[]).is_ok_and(|caller| !caller.is_here()));
        assert_eq!(get(open, "8.8.8.8", &[]), Err(Refusal::Stranger));
        // Passed on for someone else.
        let forwarded = [("x-forwarded-for", "8.8.8.8")];
        assert_eq!(get(closed, "127.0.0.1", &forwarded), Err(Refusal::Stranger));
        assert!(get(open, "127.0.0.1", &forwarded).is_ok_and(|caller| !caller.is_here()));
    }

    #[test]
    fn asks_programs_here_for_the_key() {
        let mut settings = Settings::default();
        settings.server.web_ui = true;
        settings.server.allow_lan = true;
        let caller = |from: &str| {
            let asked = Asked {
                from: from.parse().unwrap(),
                method: &Method::GET,
                uri: &Uri::from_static("/api/status"),
                headers: &HeaderMap::new(),
                needs_key: true,
            };
            asked.caller(&settings)
        };
        assert_eq!(caller("127.0.0.1"), Err(Refusal::Stranger));
        assert!(caller(HOME).is_ok_and(|caller| !caller.is_here()));
    }

    #[test]
    fn asks_for_the_password() {
        let locked = |settings: &mut Settings| {
            open(settings);
            settings.server.password = "secret".into();
        };
        let get = |from, path, headers| check(locked, from, Method::GET, path, headers);
        assert_eq!(get("127.0.0.1", "/api/status", &[]), Err(Refusal::Password));
        assert_eq!(get(HOME, "/api/status", &[]), Err(Refusal::Password));
        let cookie = |value| [("cookie", value)];
        let wrong = cookie("sabiko_session=guess");
        assert_eq!(get(HOME, "/api/status", &wrong), Err(Refusal::Password));
        let right = cookie("a=b; sabiko_session=known");
        assert!(get(HOME, "/api/status", &right).is_ok());
        assert!(get("127.0.0.1", "/api/status", &right).is_ok_and(Caller::is_here));
        // To be able to give it.
        assert!(get(HOME, "/", &[]).is_ok());
        assert!(get(HOME, LOGIN, &[]).is_ok());
    }

    #[test]
    fn refuses_other_sites() {
        let ask = |method, path, headers: &[(&'static str, &str)]| {
            check(open, "127.0.0.1", method, path, headers)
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
        // Another computer's pieces of a file.
        let upload = |headers| ask(Method::POST, "/api/peer/upload", headers);
        assert!(upload(&[]).is_ok());
        assert_eq!(upload(&[("origin", "https://evil.example")]), other);
    }

    #[test]
    fn has_no_page_while_its_off() {
        let off = |settings: &mut Settings| {
            open(settings);
            settings.server.web_ui = false;
            settings.sharing.enabled = true;
        };
        let get = |path| check(off, HOME, Method::GET, path, &[]);
        assert_eq!(get("/"), Err(Refusal::PageOff));
        assert_eq!(get("/api/status"), Err(Refusal::PageOff));
        assert!(get("/api/peer/hello").is_ok());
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
