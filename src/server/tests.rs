//! The server as browsers and programs find it, over this computer's own
//! network.

use std::net::TcpListener;
use std::sync::Arc;

use serde_json::{Value, json};
use ureq::http::Response;
use ureq::{Agent, Body};

use super::*;
use crate::db::Db;

/// Sabiko with its page, and what asks it for things.
struct Computer {
    backend: Arc<Backend>,
    address: String,
    _dir: tempfile::TempDir,
}

/// A browser that's new each time: this one would keep its cookies too.
fn agent() -> Agent {
    let config = Agent::config_builder().http_status_as_error(false);
    config.proxy(None).build().into()
}

impl Computer {
    fn new(change: impl Fn(&mut Settings)) -> Self {
        let dir = tempfile::tempdir().unwrap();
        // One that's free now.
        let free = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        let mut settings = Settings::default();
        settings.server.port = port;
        settings.server.web_ui = true;
        settings.server.allow_lan = true;
        change(&mut settings);
        settings
            .save(&Db::open(&dir.path().join("sabiko.db")).unwrap())
            .unwrap();
        let backend = Backend::open_in(dir.path()).unwrap();
        backend.server.follow(&backend);
        assert_eq!(backend.server.trouble(), None);
        Self {
            backend,
            address: format!("http://127.0.0.1:{port}"),
            _dir: dir,
        }
    }

    fn get(&self, path: &str, headers: &[(&str, &str)]) -> Response<Body> {
        let mut request = agent().get(format!("{}{path}", self.address));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        request.call().unwrap()
    }

    fn post(&self, path: &str, headers: &[(&str, &str)], what: &Value) -> Response<Body> {
        let mut request = agent().post(format!("{}{path}", self.address));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        request.send_json(what).unwrap()
    }
}

/// Has the server take the request for another device's.
const FROM_HOME: (&str, &str) = ("x-forwarded-for", "192.168.1.4");

/// What a browser shows after an answer.
fn cookie(answer: &Response<Body>) -> String {
    let cookie = answer.headers()["set-cookie"].to_str().unwrap();
    cookie.split(';').next().unwrap().to_owned()
}

#[test]
fn asks_for_the_password_here_too() {
    let computer = Computer::new(|_| {});
    let status = |headers: &[(&str, &str)]| computer.get("/api/status", headers).status();
    assert_eq!(status(&[]), 200);
    // Whoever chooses one goes on without giving it.
    let password = json!({"server": {"password": "secret"}});
    let chosen = computer.post("/api/settings", &[], &password);
    assert_eq!(chosen.status(), 200);
    assert_eq!(status(&[]), 401);
    assert_eq!(status(&[("cookie", &cookie(&chosen))]), 200);
    // Another browser here has to, and is still here then.
    let login = |given: &str| computer.post("/api/login", &[], &json!({"password": given}));
    assert_eq!(login("guess").status(), 401);
    let session = cookie(&login("secret"));
    let mut app = computer.get("/api/app", &[("cookie", &session)]);
    let app: Value = app.body_mut().read_json().unwrap();
    assert_eq!(app["isHere"], true);
    // What Sabiko starts itself shows its key.
    let key = computer.backend.server.own_key();
    assert_eq!(status(&[(guard::OWN_KEY, key)]), 200);
}

#[test]
fn lets_only_known_devices_delete() {
    let clear = |computer: &Computer, headers: &[(&str, &str)]| {
        let mut request = agent()
            .delete(format!("{}/api/history", computer.address))
            .header("content-type", "application/json");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        request.call().unwrap().status()
    };
    let hash = "a1".repeat(20);
    let act = |computer: &Computer, act: &str, headers: &[(&str, &str)]| {
        let path = format!("/api/torrents/{act}");
        let files = json!({"files": true});
        computer.post(&path, headers, &files).status()
    };
    let open = Computer::new(|_| {});
    assert_eq!(clear(&open, &[]), 200);
    assert_eq!(clear(&open, &[FROM_HOME]), 403);
    assert_eq!(act(&open, &format!("{hash}/remove"), &[FROM_HOME]), 403);
    // There's no torrent client, which is all that's in its way.
    assert_eq!(act(&open, &format!("{hash}/pause"), &[FROM_HOME]), 500);

    let locked = Computer::new(|settings| settings.server.password = "secret".to_owned());
    let session = cookie(&locked.post("/api/login", &[FROM_HOME], &json!({"password": "secret"})));
    assert_eq!(clear(&locked, &[FROM_HOME]), 401);
    assert_eq!(clear(&locked, &[FROM_HOME, ("cookie", &session)]), 200);
}
