//! What this computer answers the others, at the addresses Aniko has it.

use std::collections::HashMap;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::header::{
    ACCEPT_ENCODING, CACHE_CONTROL, CONTENT_ENCODING, CONTENT_TYPE, ETAG, IF_NONE_MATCH,
};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::from_fn_with_state;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::account::{Sealed, tag_of};
use super::ask::Hello;
use super::awake::Awake;
use super::caller::{Allowed, Answer, Caller, Paired, Refused, SharedFile, prove, work};
use super::parental::{Watched, keep_watched};
use super::subtitles::{self, Subtitles};
use super::sync::BATCH;
use super::{Sharing, VERSION, helping, manga, network, sending};
use crate::anicli::AniCli;
use crate::backend::Backend;
use crate::history::Entry;

/// Everything under `/api/peer/`. A request is read, and who it's from
/// proven, before it gets anywhere: [`prove`].
///
/// Playing for who can't play the files as they are, like Aniko's TV app and
/// browsers, needs videos converted: `local/{transcode,seekpoint,thumb}`,
/// `local/hls`, the rest of what `local/probe` says and subtitles as WebVTT.
/// That's for these routes too, next to [`probe`], for a [`SharedFile`].
pub fn routes(b: &Arc<Backend>) -> Router<Arc<Backend>> {
    let library = Router::new()
        .route("/whoami", get(whoami))
        .route("/hello", get(hello))
        .route("/files", get(files))
        .route("/history", get(history).post(take_history))
        .route("/anilist", get(login))
        .route("/parental/watched", post(watched))
        .route("/prefs", post(super::hub::take_prefs))
        .route("/blobs/{kind}", post(super::hub::take_blob))
        .route("/local/file", get(file))
        .route("/local/probe", get(probe))
        .route("/local/subtitle", get(subtitle));
    let all = library
        .merge(helping::routes())
        .merge(manga::routes())
        .fallback(|| async { Refused::missing("this computer can't do that") });
    Router::new()
        .nest("/api/peer", all)
        // How much is read is up to who asks.
        .layer(DefaultBodyLimit::disable())
        .layer(from_fn_with_state(Arc::clone(b), prove))
}

/// Reads JSON, whatever it's said to be: some don't say.
pub fn read<T: DeserializeOwned>(body: &Bytes, most: usize) -> Answer<T> {
    if body.len() > most {
        let why = "that's too much at once".to_owned();
        return Err(Refused(StatusCode::PAYLOAD_TOO_LARGE, why));
    }
    serde_json::from_slice(body).map_err(|e| Refused::bad(format!("that can't be read: {e}")))
}

// --- who this is ---------------------------------------------------------------

impl Sharing {
    /// What this computer is, and what who asks gets of it.
    fn hello(&self, b: &Backend, caller: Option<&Caller>) -> Hello {
        let mut hello = Hello {
            id: self.identity.id.clone(),
            name: self.name(b),
            key: self.identity.public_key(),
            version: VERSION.to_owned(),
            platform: std::env::consts::OS.to_owned(),
            ..Hello::default()
        };
        let Some(caller) = caller.filter(|caller| caller.is_allowed) else {
            return hello;
        };
        hello.shares = true;
        hello.files = self.shared_files(b, caller.rules.as_ref()).version.clone();
        hello.user = b.account();
        if caller.may_use_account && self.account_host(&b.db).is_none() {
            // Only its own: one that's borrowed isn't its to give.
            hello.account = b.anilist.token().map_or(String::new(), |t| tag_of(&t));
        }
        hello.downloads = caller.may_download;
        hello.ani_cli = AniCli::is_installed(&b.settings().ani_cli);
        hello.wake = network::own_macs();
        hello.parental.clone_from(&caller.rules);
        hello
    }
}

/// Who this is, for anyone at home.
async fn whoami(State(b): State<Arc<Backend>>) -> Answer<Json<Hello>> {
    work(b, |b| Ok(Json(b.sharing.hello(b, None)))).await
}

/// The same with what's shared with who asks.
async fn hello(State(b): State<Arc<Backend>>, caller: Caller) -> Answer<Json<Hello>> {
    work(b, move |b| Ok(Json(b.sharing.hello(b, Some(&caller))))).await
}

async fn files(
    State(b): State<Arc<Backend>>,
    Allowed(caller): Allowed,
    headers: HeaderMap,
) -> Answer<Response> {
    let shared = work(b, move |b| {
        Ok(b.sharing.shared_files(b, caller.rules.as_ref()))
    })
    .await?;
    let etag = format!("\"{}\"", shared.version);
    let header = |name| headers.get(name).and_then(|value| value.to_str().ok());
    let mut response = if header(IF_NONE_MATCH) == Some(&etag) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        let kind = (CONTENT_TYPE, "application/json");
        if header(ACCEPT_ENCODING).is_some_and(|accepted| accepted.contains("gzip")) {
            let encoding = (CONTENT_ENCODING, "gzip");
            ([kind, encoding], shared.gzipped.clone()).into_response()
        } else {
            ([kind], shared.json.clone()).into_response()
        }
    };
    let headers = response.headers_mut();
    headers.insert(CACHE_CONTROL, "no-cache".parse().map_err(internal)?);
    headers.insert(ETAG, etag.parse().map_err(internal)?);
    Ok(response)
}

fn internal(e: impl std::fmt::Display) -> Refused {
    Refused(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

// --- what's watched ---------------------------------------------------------------

/// Refuses those on another AniList account.
fn check_user(b: &Backend, caller: &Caller) -> Answer<()> {
    if caller.is_same_user(b) {
        return Ok(());
    }
    Err(Refused::forbidden(
        "not logged into the same AniList account",
    ))
}

async fn history(
    State(b): State<Arc<Backend>>,
    Paired(caller): Paired,
    Query(wanted): Query<HashMap<String, String>>,
) -> Answer<Json<Vec<Entry>>> {
    work(b, move |b| {
        check_user(b, &caller)?;
        let number = |name: &str| wanted.get(name).map(|n| n.parse().unwrap_or(0));
        let mut entries = if wanted.get("latest").is_some_and(|latest| latest == "1") {
            b.history.latest(BATCH)
        } else if let Some(after) = number("after") {
            b.history.after(after, BATCH)
        } else {
            b.history.since(number("since").unwrap_or(0), BATCH)
        };
        if let Some(rules) = &caller.rules {
            let ids: Vec<_> = entries.iter().map(|entry| entry.media_id).collect();
            let blocked = b.anilist.blocked(rules, &ids);
            entries.retain(|entry| !blocked.contains_key(&entry.media_id));
        }
        Ok(Json(entries))
    })
    .await
}

async fn take_history(
    State(b): State<Arc<Backend>>,
    Paired(caller): Paired,
    body: Bytes,
) -> Answer<Json<Value>> {
    work(b, move |b| {
        check_user(b, &caller)?;
        let entries: Option<Vec<Entry>> = read(&body, 4 << 20)?;
        b.sharing.merge(b, entries.unwrap_or_default());
        Ok(Json(Value::Null))
    })
    .await
}

async fn login(State(b): State<Arc<Backend>>, Allowed(caller): Allowed) -> Answer<Json<Sealed>> {
    work(b, move |b| {
        if !caller.may_use_account {
            return Err(Refused::forbidden(
                "this computer doesn't share its AniList account with you",
            ));
        }
        let sealed = b.sharing.sealed_login(b, &caller.id);
        Ok(Json(sealed.map_err(|e| Refused::forbidden(&e.0))?))
    })
    .await
}

/// What a device this computer set parental controls for watched.
async fn watched(
    State(b): State<Arc<Backend>>,
    caller: Caller,
    body: Bytes,
) -> Answer<Json<Value>> {
    work(b, move |b| {
        if caller.rules.is_none() {
            return Err(Refused::bad("there are no parental controls for you here"));
        }
        let all: Option<Vec<Watched>> = read(&body, 1 << 20)?;
        keep_watched(&b.db, &caller.id, all.unwrap_or_default())?;
        b.changed();
        Ok(Json(Value::Null))
    })
    .await
}

// --- playing -------------------------------------------------------------------------

async fn file(
    State(b): State<Arc<Backend>>,
    SharedFile(file): SharedFile,
    headers: HeaderMap,
) -> Answer<Response> {
    let awake = Awake::hold(&b);
    sending::send(&file.path, &headers, awake).await
}

/// What a player has to know of a file that it can't see in it.
async fn probe(State(b): State<Arc<Backend>>, SharedFile(file): SharedFile) -> Answer<Json<Value>> {
    work(b, move |_| {
        let path = &file.path;
        let there = path.metadata();
        let there = there.map_err(|_| Refused::missing("that file isn't there any more"))?;
        Ok(Json(json!({
            "path": path,
            "container": path.extension().unwrap_or_default().to_string_lossy().to_lowercase(),
            "size": there.len(),
            "externalSubs": subtitles::next_to(path),
        })))
    })
    .await
}

/// One of a video's own subtitle files, as it is.
async fn subtitle(
    State(b): State<Arc<Backend>>,
    SharedFile(file): SharedFile,
    Query(wanted): Query<HashMap<String, String>>,
) -> Answer<Response> {
    let found = work(b, move |_| {
        let wanted = wanted.get("external").map(String::as_str);
        let is_it = |s: &Subtitles| Some(&*s.path.to_string_lossy()) == wanted;
        let found = subtitles::next_to(&file.path);
        let found = found.into_iter().find(is_it);
        found.ok_or_else(|| Refused::missing("those subtitles aren't there"))
    })
    .await?;
    sending::send(&found.path, &HeaderMap::new(), ()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_json_up_to_a_size() {
        let body = Bytes::from_static(b"[1,2]");
        assert_eq!(read::<Vec<i32>>(&body, 10).unwrap(), [1, 2]);
        let refused = read::<Vec<i32>>(&body, 4).unwrap_err();
        assert_eq!(refused.0, StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(
            read::<Vec<String>>(&body, 10).unwrap_err().0,
            StatusCode::BAD_REQUEST
        );
    }
}
