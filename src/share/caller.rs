//! Who asks this computer for something, and what each may have: every request
//! has to be proven to come from a computer at home, and only what the user
//! gave that one is answered.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

use axum::body::HttpBody;
use axum::body::{Body, Bytes, to_bytes};
use axum::extract::{ConnectInfo, FromRequestParts, Request, State};
use axum::http::header::{
    CONTENT_LENGTH, CONTENT_SECURITY_POLICY, CONTENT_TYPE, DATE, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json, RequestPartsExt};
use chrono::Utc;
use serde_json::json;

use super::identity::{Asked, REPLY, REPLY_BODY, Said, Signature};
use super::network::is_at_home;
use super::peers::Peer;
use super::rules::Rules;
use super::{Sharing, lock};
use crate::backend::Backend;
use crate::library::LocalFile;
use crate::util::{Error, Result, unix_now};

/// The one question that who asks needn't prove anything for.
const WHOAMI: &str = "/api/peer/whoami";

/// How much is read of a request: of one from a computer that nothing is
/// shared with, not even that.
const MAX_BODY: usize = 16 << 20;
const MAX_STRANGERS_BODY: usize = 1 << 20;

/// The most of an answer that's gathered to prove it. Anything longer is a
/// file, of which others ask for parts.
const MAX_PROVEN: u64 = 64 << 20;

/// What an answer says once it's unpacked, for one that goes out packed.
#[derive(Clone)]
pub struct Plain(pub Bytes);

/// Why something isn't answered.
#[derive(Debug)]
pub struct Refused(pub StatusCode, pub String);

impl Refused {
    pub fn forbidden(why: &str) -> Self {
        Self(StatusCode::FORBIDDEN, why.to_owned())
    }

    pub fn missing(why: &str) -> Self {
        Self(StatusCode::NOT_FOUND, why.to_owned())
    }

    pub fn bad(why: impl Into<String>) -> Self {
        Self(StatusCode::BAD_REQUEST, why.into())
    }
}

impl From<Error> for Refused {
    fn from(e: Error) -> Self {
        Self::bad(e.0)
    }
}

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

pub type Answer<T> = Result<T, Refused>;

/// Does what reads files or the database off the threads that serve.
pub async fn work<T: Send + 'static>(
    b: Arc<Backend>,
    job: impl FnOnce(&Arc<Backend>) -> Answer<T> + Send + 'static,
) -> Answer<T> {
    tokio::task::spawn_blocking(move || job(&b))
        .await
        .unwrap_or_else(|e| {
            let status = StatusCode::INTERNAL_SERVER_ERROR;
            Err(Refused(status, format!("Aniko couldn't do that: {e}")))
        })
}

/// Another computer that's known to be who it says.
#[derive(Debug, Clone)]
pub struct Caller {
    pub id: String,
    pub name: String,
    /// The AniList account it says it's on.
    pub user: i64,
    pub is_own: bool,
    pub is_allowed: bool,
    pub is_paired: bool,
    pub may_use_account: bool,
    pub may_download: bool,
    /// What it may watch, when that isn't everything.
    pub rules: Option<Rules>,
}

impl Caller {
    fn new(peer: &Peer, user: i64) -> Self {
        let known = &peer.known;
        Self {
            id: peer.id.clone(),
            name: peer.name().to_owned(),
            user,
            is_own: peer.is_own(),
            is_allowed: known.allowed,
            is_paired: peer.is_paired(),
            may_use_account: known.allowed && known.account,
            may_download: known.allowed && known.downloads,
            rules: peer.active_rules().cloned(),
        }
    }

    /// Whether it says it's on the account that's logged in here.
    pub fn is_on_account(&self, b: &Backend) -> bool {
        self.user > 0 && self.user == b.account()
    }

    /// Whether it's another device of the user who's logged in here.
    pub fn is_same_user(&self, b: &Backend) -> bool {
        self.is_own && self.is_on_account(b)
    }

    /// Refuses what its rules keep away.
    pub fn check(&self, b: &Backend, id: i64) -> Answer<()> {
        if let Some(rules) = &self.rules
            && let Some(reason) = b.anilist.blocked(rules, &[id]).remove(&id)
        {
            return Err(Refused::forbidden(&reason.message()));
        }
        Ok(())
    }
}

/// One this computer shares its library with.
pub struct Allowed(pub Caller);

/// One that shares with this computer, or the other way around.
pub struct Paired(pub Caller);

/// One that may download to this computer.
pub struct Downloader(pub Caller);

impl<S: Send + Sync> FromRequestParts<S> for Caller {
    type Rejection = Refused;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Answer<Self> {
        let caller = parts.extract::<Extension<Self>>().await;
        caller
            .map(|Extension(caller)| caller)
            .map_err(|_| Refused(StatusCode::UNAUTHORIZED, "who asks isn't known".to_owned()))
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Allowed {
    type Rejection = Refused;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Answer<Self> {
        let caller: Caller = parts.extract().await?;
        if !caller.is_allowed {
            return Err(Refused::forbidden("this library isn't shared with you"));
        }
        Ok(Self(caller))
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Paired {
    type Rejection = Refused;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Answer<Self> {
        let caller: Caller = parts.extract().await?;
        if !caller.is_paired {
            return Err(Refused::forbidden("this computer doesn't share with yours"));
        }
        Ok(Self(caller))
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Downloader {
    type Rejection = Refused;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Answer<Self> {
        let Allowed(caller) = parts.extract().await?;
        if !caller.may_download {
            return Err(Refused::forbidden(
                "this computer doesn't take downloads from yours",
            ));
        }
        Ok(Self(caller))
    }
}

/// Whether a file goes to others: those of an anime, from this computer.
pub fn is_shared(file: &LocalFile) -> bool {
    file.media_id > 0 && file.host.is_none() && !file.ignored
}

/// Lets only those through who prove who they are, and proves the answers to
/// be this computer's.
pub async fn prove(
    State(b): State<Arc<Backend>>,
    ConnectInfo(from): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    if !b.settings().sharing.enabled {
        return Refused::forbidden("library sharing is off").into_response();
    }
    if !is_at_home(from.ip()) {
        return Refused::forbidden("not from the home network").into_response();
    }
    let site = request.headers().get("sec-fetch-site");
    if site.is_some_and(|site| site != "none" && site != "same-origin") {
        return Refused::forbidden("not for other web pages").into_response();
    }
    if request.uri().path() == WHOAMI {
        return next.run(request).await;
    }
    let (parts, body) = request.into_parts();
    let known = parts.headers.get("x-kumo-peer-id");
    let known = known.and_then(|id| id.to_str().ok()).unwrap_or_default();
    let is_paired = b.sharing.is_paired(known);
    let limit = if is_paired {
        MAX_BODY
    } else {
        MAX_STRANGERS_BODY
    };
    let length = parts.headers.get(CONTENT_LENGTH);
    let length = length.and_then(|l| l.to_str().ok()?.parse::<usize>().ok());
    let is_too_large = length.is_some_and(|length| length > limit);
    let body = if is_too_large {
        None
    } else {
        to_bytes(body, limit).await.ok()
    };
    let Some(body) = body else {
        let text = "too large".to_owned();
        return Refused(StatusCode::PAYLOAD_TOO_LARGE, text).into_response();
    };

    let date = Utc::now().format("%a, %d %b %Y %H:%M:%S GMT").to_string();
    let checked = {
        let (b, body) = (Arc::clone(&b), body.clone());
        tokio::task::spawn_blocking(move || {
            let proven = b.sharing.verify(&b, &parts, &body, from);
            (parts, proven)
        })
        .await
    };
    let Ok((mut parts, (caller, reply))) = checked else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let mut response = match caller {
        Ok(caller) => {
            parts.extensions.insert(caller);
            next.run(Request::from_parts(parts, Body::from(body))).await
        }
        Err(why) => {
            let text = format!("this computer can't tell who you are: {why}");
            Refused(StatusCode::UNAUTHORIZED, text).into_response()
        }
    };
    // Also when it's refused for its time: this says what time it is here.
    if let Some(signature) = reply {
        response = prove_body(response, &signature, &date).await;
        let headers = response.headers_mut();
        if let (Ok(proof), Ok(date)) = (signature.reply(&date).parse(), date.parse()) {
            headers.insert(REPLY, proof);
            headers.insert(DATE, date);
        }
    }
    let headers = response.headers_mut();
    // What's a file here is no page.
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(
        CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("sandbox; default-src 'none'"),
    );
    response
}

/// Proves what an answer says too, unless it's part of a file or as long as
/// one.
async fn prove_body(response: Response, signature: &Signature, date: &str) -> Response {
    let length = response.headers().get(CONTENT_LENGTH);
    let length = length.and_then(|length| length.to_str().ok()?.parse().ok());
    let length = length.or_else(|| response.body().size_hint().exact());
    if signature.is_for_ticket()
        || response.status() == StatusCode::PARTIAL_CONTENT
        || length.is_none_or(|length| length > MAX_PROVEN)
    {
        return response;
    }
    let (parts, body) = response.into_parts();
    let Ok(body) = to_bytes(body, MAX_PROVEN as usize).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let kind = parts.headers.get(CONTENT_TYPE);
    let proof = signature.reply_body(&Said {
        date,
        status: parts.status.as_u16(),
        kind: kind.and_then(|kind| kind.to_str().ok()).unwrap_or(""),
        body: parts.extensions.get().map_or(&body, |Plain(plain)| plain),
    });
    let mut response = Response::from_parts(parts, Body::from(body));
    if let Ok(proof) = proof.parse() {
        response.headers_mut().insert(REPLY_BODY, proof);
    }
    response
}

impl Sharing {
    fn is_paired(&self, id: &str) -> bool {
        lock(&self.peers).get(id).is_some_and(Peer::is_paired)
    }

    /// Who a request is from, and what proves its answer.
    fn verify(
        &self,
        b: &Arc<Backend>,
        parts: &Parts,
        body: &Bytes,
        from: SocketAddr,
    ) -> (Result<Caller>, Option<Signature>) {
        let asked = Asked {
            method: parts.method.as_str(),
            path: parts.uri.path_and_query().map_or("/", |p| p.as_str()),
            headers: &parts.headers,
            body,
        };
        let (sender, signature) = match self.identity.verify(&asked, unix_now()) {
            Ok(proven) => proven,
            Err(unproven) => return (Err(unproven.reason), unproven.signature),
        };
        let now = Instant::now();
        let mut peers = lock(&self.peers);
        let peer = peers.meet(&sender.id, &sender.key);
        let was_online = peer.is_online(now);
        if !sender.name.is_empty() {
            peer.known.name = sender.name;
        }
        let is_news = peer.known.caller_user != sender.user && peer.is_paired();
        if sender.is_ticket {
            // A player's, which may be elsewhere.
            peer.saw(now);
        } else {
            if sender.port > 0 && peer.known.manual.is_empty() {
                peer.known.addr = Some(from.ip().to_canonical());
                peer.known.port = sender.port;
            }
            peer.proved(now);
        }
        peer.known.caller_user = sender.user;
        let caller = Caller::new(peer, sender.user);
        if is_news {
            peers.save(&b.db);
        }
        drop(peers);
        if !was_online {
            b.redraw();
            if caller.is_paired && !sender.is_ticket {
                self.sync_soon(b, &caller.id);
            }
        }
        (Ok(caller), Some(signature))
    }
}
