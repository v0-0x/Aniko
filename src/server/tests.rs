//! The server as others find it, over this computer's own network.

use std::net::{TcpListener, TcpStream};
use std::sync::Arc;

use serde_json::{Value, json};
use ureq::http::Response;
use ureq::{Agent, Body};

use super::*;
use crate::db::Db;
use crate::settings::Settings;

/// Sabiko, and what asks it for things.
struct Computer {
    backend: Arc<Backend>,
    address: SocketAddr,
    _dir: tempfile::TempDir,
}

fn agent() -> Agent {
    let config = Agent::config_builder().http_status_as_error(false);
    config.proxy(None).build().into()
}

type Headers<'a> = &'a [(&'a str, &'a str)];

impl Computer {
    fn new(shares: bool, page: Option<Page>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        // One that's free now.
        let free = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = free.local_addr().unwrap();
        drop(free);
        let mut settings = Settings::default();
        settings.server.port = address.port();
        settings.sharing.enabled = shares;
        settings
            .save(&Db::open(&dir.path().join("sabiko.db")).unwrap())
            .unwrap();
        let backend = Backend::open_in(dir.path()).unwrap();
        if let Some(page) = page {
            backend.server.show_page(page);
        }
        backend.server.follow(&backend);
        assert_eq!(backend.server.trouble(), None);
        Self {
            backend,
            address,
            _dir: dir,
        }
    }

    fn get(&self, path: &str, headers: Headers<'_>) -> Response<Body> {
        let mut request = agent().get(format!("http://{}{path}", self.address));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        request.call().unwrap()
    }

    fn post(&self, path: &str, headers: Headers<'_>, what: &Value) -> Response<Body> {
        let mut request = agent().post(format!("http://{}{path}", self.address));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        request.send_json(what).unwrap()
    }
}

/// What's sent without knowing the key, also by those who had the page before.
const STRANGERS: [Headers<'static>; 4] = [
    &[],
    &[("x-sabiko-key", "")],
    &[("cookie", "sabiko_app=; sabiko_session=")],
    &[("x-forwarded-for", "192.168.1.4")],
];

#[test]
fn a_computer_has_no_page() {
    let computer = Computer::new(true, None);
    for headers in STRANGERS {
        for path in [
            "/",
            "/app.js",
            "/index.html",
            "/api",
            "/api/",
            "/api/app",
            "/api/status",
            "/api/settings",
            "/api/folders",
            "/api/log",
            "/api/backup?logins=true",
            "/api/network",
            "/api/peer",
            "//api/status",
            "/api/peer%2f..%2fstatus",
        ] {
            let status = computer.get(path, headers).status();
            assert_eq!(status, 403, "{path} with {headers:?}");
        }
        for path in ["/api/login", "/api/settings", "/api/play", "/api/scan"] {
            let status = computer.post(path, headers, &json!({})).status();
            assert_eq!(status, 403, "{path} with {headers:?}");
        }
        // What isn't another computer's isn't there either.
        let climbs = computer.get("/api/peer/../status", headers).status();
        assert!(climbs == 401 || climbs == 403, "{climbs}");
    }
    // Others find it, and have to prove who they are for more.
    assert_eq!(computer.get("/api/peer/whoami", &[]).status(), 200);
    assert_eq!(computer.get("/api/peer/files", &[]).status(), 401);
}

#[test]
fn a_computer_that_shares_nothing_has_no_server() {
    let computer = Computer::new(false, None);
    assert_eq!(computer.backend.server.address(), None);
    assert!(TcpStream::connect(computer.address).is_err());
}

#[test]
fn the_app_shows_its_key() {
    let page = Page {
        port: None,
        key: Some("known".to_owned()),
    };
    let phone = Computer::new(false, Some(page));
    let address = phone.backend.server.address().unwrap();
    assert!(address.ip().is_loopback());
    for path in ["/", "/app.js", "/api/status", "/api/settings"] {
        let status = |headers| phone.get(path, headers).status();
        for headers in STRANGERS {
            assert_eq!(status(headers), 403, "{path} with {headers:?}");
        }
        assert_eq!(status(&[(guard::KEY, "guess")]), 403);
        assert_eq!(status(&[(guard::KEY, "known")]), 200);
        assert_eq!(status(&[("cookie", "sabiko_app=known")]), 200);
    }
    let change = json!({"playback": {"volumeBoost": true}});
    let save = |headers: Headers<'_>| phone.post("/api/settings", headers, &change).status();
    assert_eq!(save(&[]), 403);
    let cookie = ("cookie", "sabiko_app=known");
    assert_eq!(save(&[cookie, ("origin", "https://evil.example")]), 403);
    assert!(!phone.backend.settings().playback.volume_boost);
    assert_eq!(save(&[cookie]), 200);
    assert!(phone.backend.settings().playback.volume_boost);
}
