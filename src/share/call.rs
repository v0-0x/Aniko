//! Asking another computer for something: each request is signed, and each
//! answer has to be proven to come from it.

use std::io::ErrorKind;
use std::sync::LazyLock;
use std::time::Duration;

use chrono::DateTime;
use serde::Serialize;
use serde::de::DeserializeOwned;
use ureq::Agent;
use ureq::http::{Request, StatusCode};

use super::identity::{CLOCK_SKEW, PeerKey, REPLY, REPLY_BODY, Said};
use super::json;
use super::peers::Peer;
use crate::backend::Backend;
use crate::db::to_json;
use crate::util::{Error, Result, unix_now};

/// No proxy leads to a computer at home, and none sends elsewhere.
pub(super) static AGENT: LazyLock<Agent> = LazyLock::new(|| {
    Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(5)))
        .http_status_as_error(false)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .proxy(None)
        .user_agent(concat!("Sabiko/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
});

/// How long an ordinary answer may take.
pub const PATIENCE: Duration = Duration::from_secs(15);
/// The same for what goes along while something is watched.
pub const SHORTLY: Duration = Duration::from_secs(5);

const MAX_ANSWER: u64 = 64 << 20;
/// What one that doesn't prove who it is may take.
const MAX_MESSAGE: u64 = 4096;

/// Whom to ask, as known when asking.
#[derive(Clone)]
pub struct Target {
    pub id: String,
    pub name: String,
    key: PeerKey,
    address: String,
    clock_offset: i64,
    proves_bodies: bool,
}

impl Target {
    pub fn of(peer: &Peer) -> Result<Self> {
        let address = peer.address();
        Ok(Self {
            id: peer.id.clone(),
            name: peer.name().to_owned(),
            key: peer.key.clone(),
            address: address
                .ok_or_else(|| Error(format!("{} isn't on the network now.", peer.name())))?,
            clock_offset: peer.clock_offset,
            proves_bodies: peer.known.proves_bodies,
        })
    }

    pub fn key(&self) -> &PeerKey {
        &self.key
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.address)
    }
}

/// What to ask for.
pub struct Call<'a> {
    method: &'a str,
    /// With its query.
    path: &'a str,
    body: Vec<u8>,
    content_type: &'static str,
    patience: Duration,
    /// What's here already.
    pub etag: Option<String>,
}

impl<'a> Call<'a> {
    pub fn get(path: &'a str) -> Self {
        Self {
            method: "GET",
            path,
            body: Vec::new(),
            content_type: "",
            patience: PATIENCE,
            etag: None,
        }
    }

    pub fn post(path: &'a str, body: &impl Serialize) -> Self {
        Self {
            method: "POST",
            body: to_json(body).into_bytes(),
            content_type: "application/json",
            ..Self::get(path)
        }
    }

    pub fn post_bytes(path: &'a str, body: Vec<u8>) -> Self {
        Self {
            method: "POST",
            body,
            content_type: "application/octet-stream",
            ..Self::get(path)
        }
    }

    pub fn within(self, patience: Duration) -> Self {
        Self { patience, ..self }
    }

    /// Asks, and takes any answer that's `target`'s own.
    pub fn send(&self, b: &Backend, target: &Target) -> Result<Answer> {
        let asker = b.sharing.asker(b);
        let mut offset = target.clock_offset;
        loop {
            let request = (self.method, self.path, self.body.as_slice());
            let sent = unix_now();
            let to = (target.id.as_str(), &target.key);
            let (headers, signature) =
                b.sharing
                    .identity
                    .sign(to, &asker, request, sent + offset, false)?;
            let mut builder = Request::builder()
                .method(self.method)
                .uri(target.url(self.path));
            for (name, value) in headers {
                builder = builder.header(name, value);
            }
            if !self.content_type.is_empty() {
                builder = builder.header("content-type", self.content_type);
            }
            if let Some(etag) = &self.etag {
                builder = builder.header("if-none-match", etag);
            }
            let request = builder
                .body(self.body.as_slice())
                .map_err(|e| Error::new(e.to_string()))?;
            let request = AGENT
                .configure_request(request)
                .timeout_global(Some(self.patience))
                .build();
            let mut response = AGENT.run(request).map_err(|e| explain(&target.name, &e))?;
            let body = response.body_mut().with_config().limit(MAX_ANSWER);
            let body = body.read_to_vec().map_err(|e| explain(&target.name, &e))?;
            let headers = response.headers();
            let header = |name: &str| {
                let value = headers.get(name).and_then(|v| v.to_str().ok());
                value.unwrap_or_default()
            };
            let date = header("date");
            if !signature.is_reply(header(REPLY), date) {
                return Err(Error(format!(
                    "The answer can't be checked as {}'s. Is the latest version running there, \
                     with library sharing on?",
                    target.name
                )));
            }
            let status = response.status();
            let proof = header(REPLY_BODY);
            let said = Said {
                date,
                status: status.as_u16(),
                kind: header("content-type"),
                body: &body,
            };
            let proves_body = !proof.is_empty();
            if proves_body && !signature.is_reply_body(proof, &said) {
                return Err(Error(format!(
                    "What {} answered was changed on its way here.",
                    target.name
                )));
            }
            if !proves_body && target.proves_bodies {
                return Err(Error(format!(
                    "The answer can't be checked as {}'s, as it could before. If an older \
                     version is there now, update it, or remove it from your devices and add \
                     it again.",
                    target.name
                )));
            }
            // It dates its answer when it gets the request, however long the
            // answer then takes.
            let time = DateTime::parse_from_rfc2822(date).map(|t| t.timestamp());
            let known = offset;
            offset = time.map_or(known, |time| time - sent);
            b.sharing.proved(b, &target.id, offset, proves_body);
            let is_retried = known != target.clock_offset;
            if status != StatusCode::UNAUTHORIZED
                || (offset - known).abs() <= CLOCK_SKEW / 2
                || is_retried
            {
                return Ok(Answer {
                    from: target.name.clone(),
                    status,
                    is_vtt: said.kind.starts_with("text/vtt"),
                    body,
                });
            }
        }
    }

    /// The same for an answer that has to be a yes.
    pub fn ask(&self, b: &Backend, target: &Target) -> Result<Answer> {
        self.send(b, target)?.accepted()
    }

    pub fn json<T: DeserializeOwned>(&self, b: &Backend, target: &Target) -> Result<T> {
        self.ask(b, target)?.json()
    }
}

pub struct Answer {
    from: String,
    status: StatusCode,
    /// Whether it's WebVTT subtitles.
    pub is_vtt: bool,
    pub body: Vec<u8>,
}

impl Answer {
    fn accepted(self) -> Result<Self> {
        #[derive(serde::Deserialize)]
        struct Refusal {
            error: String,
        }
        if self.status.is_success() {
            return Ok(self);
        }
        let said = serde_json::from_slice(&self.body).map(|refusal: Refusal| refusal.error);
        let said = said.unwrap_or_else(|_| self.status.to_string());
        Err(Error(format!("{}: {said}", self.from)))
    }

    pub fn json<T: DeserializeOwned>(self) -> Result<T> {
        json::read(&self.body)
            .map_err(|e| Error(format!("{} answered something else: {e}", self.from)))
    }
}

/// Asks one that isn't known yet who it is, without proof.
pub fn whoami<T: DeserializeOwned>(address: &str) -> Result<T> {
    let nobody = |why: &dyn std::fmt::Display| {
        crate::log!("sharing: {address}: {why}");
        Error(format!(
            "No answer from {address}. Is Aniko open there, with library sharing on?"
        ))
    };
    let mut response = AGENT
        .get(format!("http://{address}/api/peer/whoami"))
        .config()
        .timeout_global(Some(SHORTLY))
        .build()
        .call()
        .map_err(|e| nobody(&e))?;
    if !response.status().is_success() {
        return Err(nobody(&response.status()));
    }
    let body = response.body_mut().with_config().limit(MAX_MESSAGE);
    let told = body.read_to_vec().map_err(|e| nobody(&e))?;
    json::read(&told).map_err(|_| Error(format!("{address} doesn't run Aniko.")))
}

/// Why there's no answer, in words.
fn explain(name: &str, e: &ureq::Error) -> Error {
    let why = match e {
        ureq::Error::Timeout(_) => "didn't answer in time.",
        ureq::Error::Io(e) => match e.kind() {
            ErrorKind::ConnectionRefused => "is on, but Aniko isn't open there.",
            ErrorKind::TimedOut | ErrorKind::WouldBlock => "didn't answer in time.",
            ErrorKind::UnexpectedEof | ErrorKind::ConnectionReset | ErrorKind::BrokenPipe => {
                "stopped answering."
            }
            _ => "can't be reached. Is it on?",
        },
        ureq::Error::ConnectionFailed | ureq::Error::HostNotFound => "can't be reached. Is it on?",
        e => return Error(format!("{name}: {e}")),
    };
    Error(format!("{name} {why}"))
}
