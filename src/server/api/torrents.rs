//! Looking for torrents, and those the torrent client has.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Of;
use crate::anilist::MediaId;
use crate::backend::Backend;
use crate::episodes;
use crate::providers::{TorrentQuery, TorrentResult};
use crate::server::guard::Caller;
use crate::server::reply::{Answer, json, may_delete, only_here};
use crate::settings::TorrentClientKind;
use crate::torrents::client::{ClientError, Torrent, is_hash};
use crate::torrents::{self, search::magnet_of};
use crate::util::Error;

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/api/torrents", get(list))
        .route("/api/torrents/add", post(add))
        .route("/api/torrents/start", post(start))
        .route("/api/torrents/try", post(try_client))
        .route("/api/torrents/{hash}/{act}", post(act))
        .route("/api/anime/{id}/torrents", get(search).post(download))
}

#[derive(Deserialize)]
struct Search {
    provider: Option<String>,
    #[serde(default)]
    episode: i32,
    #[serde(default)]
    batch: bool,
    #[serde(default)]
    resolution: String,
    #[serde(default)]
    text: String,
}

async fn search(
    State(backend): Of,
    Path(id): Path<MediaId>,
    Query(ask): Query<Search>,
) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let known = episodes::fetch(&b.db, id).unwrap_or_default();
        let episode = if ask.batch { 0 } else { ask.episode };
        let query = TorrentQuery {
            media: Some(b.media(id)?),
            text: ask.text.trim().to_owned(),
            episode,
            batch: ask.batch,
            resolution: ask.resolution,
            anidb_anime: known.anidb_id,
            anidb_episode: known.get(episode).map_or(0, |e| e.anidb_id),
        };
        let usual = || b.settings().torrent.default_provider.clone();
        let provider = ask.provider.unwrap_or_else(usual);
        let found = torrents::search(b, &provider, &query)?;
        let found = found.iter().map(|result| {
            json!({
                "result": result,
                "published": result.published(),
                "hasMagnet": result.has_magnet(),
                "magnet": if result.has_magnet() { magnet_of(result) } else { String::new() },
            })
        });
        let providers = torrents::providers(b).into_iter();
        let providers = providers.map(|(id, name)| json!({"id": id, "name": name}));
        Ok(json!({
            "provider": provider,
            "providers": providers.collect::<Vec<_>>(),
            "found": found.collect::<Vec<_>>(),
        }))
    })
    .await
}

/// Has the torrent client download some of what was found.
async fn download(
    State(backend): Of,
    Path(id): Path<MediaId>,
    Json(results): Json<Vec<TorrentResult>>,
) -> Answer<Json<()>> {
    json(backend, move |b| {
        torrents::download(b, &*b.media(id)?, &results)
    })
    .await
}

// --- the client -----------------------------------------------------------------------

fn describe(torrent: &Torrent) -> Value {
    json!({
        "hash": torrent.hash,
        "name": torrent.name,
        "size": torrent.size,
        "progress": torrent.progress,
        "down": torrent.down_speed,
        "up": torrent.up_speed,
        "left": torrent.seconds_left,
        "state": torrent.state.name(),
        "isActive": torrent.state.is_active(),
        "isPaused": torrent.state.is_paused(),
        "seeds": torrent.seeds,
        "peers": torrent.peers,
        "ratio": torrent.ratio,
    })
}

async fn list(State(backend): Of) -> Answer<Json<Value>> {
    json(backend, |b| {
        let settings = b.settings();
        let host = b.sharing.download_host_name(b);
        let name = match settings.torrent.default_client {
            _ if host.is_some() => "The torrent client",
            TorrentClientKind::Qbittorrent => "qBittorrent",
            TorrentClientKind::Transmission => "Transmission",
            TorrentClientKind::None => return Ok(json!({"client": null, "torrents": []})),
        };
        let client = b.torrents.client(&settings)?;
        let answer = client
            .version()
            .and_then(|version| Ok((version, client.list()?)));
        Ok(match answer {
            Ok((version, torrents)) => json!({
                "client": name,
                "host": host,
                "version": version,
                "torrents": torrents.iter().map(describe).collect::<Vec<_>>(),
            }),
            Err(e) => json!({
                "client": name,
                "host": host,
                "torrents": [],
                "error": e.to_string(),
                "needsLogin": matches!(e, ClientError::Refused(_)),
            }),
        })
    })
    .await
}

#[derive(Deserialize)]
struct Link {
    link: String,
}

async fn add(State(backend): Of, Json(ask): Json<Link>) -> Answer<Json<()>> {
    json(backend, move |b| torrents::add_link(b, &ask.link)).await
}

/// Starts the client's program.
async fn start(State(backend): Of, Extension(caller): Extension<Caller>) -> Answer<Json<()>> {
    only_here(caller)?;
    json(backend, |b| torrents::start_client(b)).await
}

/// Whether the client answers, with its version.
async fn try_client(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
) -> Answer<Json<String>> {
    only_here(caller)?;
    json(backend, |b| {
        Ok(b.torrents.client(&b.settings())?.version()?)
    })
    .await
}

#[derive(Deserialize)]
struct Files {
    /// Also delete what was downloaded.
    #[serde(default)]
    files: bool,
}

async fn act(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Path((hash, act)): Path<(String, String)>,
    Json(ask): Json<Files>,
) -> Answer<Json<()>> {
    if act == "remove" {
        may_delete(caller, &backend)?;
    }
    json(backend, move |b| {
        if !is_hash(&hash) {
            return Err(Error::new("There's no such torrent."));
        }
        let client = b.torrents.client(&b.settings())?;
        match act.as_str() {
            "pause" => client.pause(&hash),
            "resume" => client.resume(&hash),
            "remove" => client.remove(&hash, ask.files),
            _ => return Err(Error::new("That can't be done with a torrent.")),
        }?;
        Ok(())
    })
    .await
}
