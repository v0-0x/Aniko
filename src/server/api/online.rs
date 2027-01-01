//! Watching online, and the episodes that are downloaded from there.

use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Of;
use crate::anilist::MediaId;
use crate::backend::Backend;
use crate::downloads::{self, Download};
use crate::online::{self, Choice, Via};
use crate::server::reply::{Answer, json};
use crate::settings::StreamMode;
use crate::util::Error;

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/api/online/{id}", get(find))
        .route("/api/online/{id}/search", get(search))
        .route("/api/online/{id}/choose", post(choose))
        .route("/api/downloads", get(list).post(queue).delete(clear))
        .route("/api/downloads/{id}/{act}", post(act))
        .route("/api/downloads/there/{id}/{act}", post(act_there))
}

/// Where to watch something, as the page says it.
#[derive(Deserialize)]
struct Place {
    provider: String,
    mode: StreamMode,
}

impl From<Place> for Via {
    fn from(place: Place) -> Self {
        Self {
            provider: place.provider,
            mode: place.mode,
        }
    }
}

#[derive(Deserialize)]
struct Find {
    /// Both, or where it was watched last.
    provider: Option<String>,
    mode: Option<StreamMode>,
    #[serde(default)]
    refresh: bool,
}

/// What a provider has of an anime. One that's asked for is the anime's own
/// from now on.
async fn find(
    State(backend): Of,
    Path(id): Path<MediaId>,
    Query(ask): Query<Find>,
) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let mut via = online::via_for(b, id);
        if let (Some(provider), Some(mode)) = (ask.provider, ask.mode) {
            via = Via { provider, mode };
            online::save_via(b, id, &via)?;
        }
        let providers = online::providers(b).into_iter();
        let providers = providers.map(|(id, name)| json!({"id": id, "name": name}));
        let mut answer = json!({
            "provider": via.provider,
            "mode": via.mode,
            "providers": providers.collect::<Vec<_>>(),
        });
        // The page needs the providers to choose another one then.
        match online::find(b, &*b.media(id)?, via, ask.refresh) {
            Ok(found) => {
                let episodes = found.episodes.iter().filter(|e| e.number.fract() == 0.0);
                let episodes = episodes.map(|e| json!({"number": e.number, "title": e.title}));
                answer["title"] = json!(found.title);
                answer["isUnsure"] = found.is_unsure.into();
                answer["choices"] = json!(found.choices);
                answer["episodes"] = episodes.collect();
            }
            Err(e) => answer["error"] = e.0.into(),
        }
        Ok(answer)
    })
    .await
}

#[derive(Deserialize)]
struct Search {
    provider: String,
    mode: StreamMode,
    text: String,
}

async fn search(
    State(backend): Of,
    Path(id): Path<MediaId>,
    Query(ask): Query<Search>,
) -> Answer<Json<Vec<Choice>>> {
    json(backend, move |b| {
        let via = Via {
            provider: ask.provider,
            mode: ask.mode,
        };
        online::search(b, &*b.media(id)?, &via, &ask.text)
    })
    .await
}

#[derive(Deserialize)]
struct Chosen {
    #[serde(flatten)]
    place: Place,
    choice: Choice,
}

async fn choose(
    State(backend): Of,
    Path(id): Path<MediaId>,
    Json(chosen): Json<Chosen>,
) -> Answer<Json<()>> {
    json(backend, move |b| {
        online::choose(b, id, &chosen.place.into(), &chosen.choice)
    })
    .await
}

// --- downloads --------------------------------------------------------------------

fn describe(download: &Download) -> Value {
    json!({
        "id": download.id,
        "mediaId": download.media_id,
        "episode": download.episode,
        "title": download.title,
        "image": download.image,
        "mode": downloads::mode_name(download.mode),
        "provider": download.provider,
        "status": download.status,
        "isActive": download.status.is_active(),
        "isFinished": download.status.is_finished(),
        "progress": download.progress,
        "speed": download.speed,
        "left": download.left,
        "soFar": download.so_far,
        "error": download.error,
        "path": download.path,
    })
}

/// Where downloads go on this computer.
fn folder(backend: &Backend) -> Option<PathBuf> {
    let settings = backend.settings();
    let chosen =
        Some(settings.ani_cli.download_dir.clone()).filter(|dir| !dir.as_os_str().is_empty());
    chosen.or_else(|| downloads::download_dir(&settings.library))
}

/// The downloads of this computer, and those on the one that they go to.
async fn list(State(backend): Of) -> Answer<Json<Value>> {
    json(backend, |b| {
        let own = b.downloads.all();
        let own = own.iter().filter(|d| b.anilist.is_allowed(d.media_id));
        let there = b.sharing.download_host(b).and_then(|host| match host {
            Some(host) => b.sharing.downloads_on(b, &host),
            None => Ok(Vec::new()),
        });
        let (there, error) = match there {
            Ok(there) => (there, None),
            Err(e) => (Vec::new(), Some(e.0)),
        };
        Ok(json!({
            "here": own.map(describe).collect::<Vec<_>>(),
            "host": b.sharing.download_host_name(b),
            "there": there.iter().map(describe).collect::<Vec<_>>(),
            "error": error,
            "folder": folder(b),
        }))
    })
    .await
}

#[derive(Deserialize)]
struct Queue {
    id: MediaId,
    #[serde(flatten)]
    place: Place,
    episodes: Vec<i32>,
    #[serde(default)]
    quality: String,
}

async fn queue(State(backend): Of, Json(ask): Json<Queue>) -> Answer<Json<()>> {
    json(backend, move |b| {
        let quality = match ask.quality.is_empty() {
            true => b.settings().ani_cli.quality.clone(),
            false => ask.quality,
        };
        let media = b.media(ask.id)?;
        downloads::queue(b, &media, &ask.place.into(), &ask.episodes, &quality)
    })
    .await
}

async fn clear(State(backend): Of) -> Json<()> {
    backend.downloads.clear_finished();
    Json(())
}

async fn act(State(backend): Of, Path((id, act)): Path<(String, String)>) -> Answer<Json<()>> {
    let downloads = &backend.downloads;
    match act.as_str() {
        "cancel" => downloads.cancel(&id),
        "pause" => downloads.pause(&id),
        "retry" => downloads.retry(&id),
        "remove" => downloads.remove(&id),
        _ => return Err(Error::new("That can't be done with a download.").into()),
    }
    Ok(Json(()))
}

/// The same on the computer that downloads go to, which keeps its list.
async fn act_there(
    State(backend): Of,
    Path((id, act)): Path<(String, String)>,
) -> Answer<Json<()>> {
    json(backend, move |b| {
        let is_retried = match act.as_str() {
            "cancel" => false,
            "retry" => true,
            _ => return Err(Error::new("That can't be done with a download.")),
        };
        let host = b.sharing.download_host(b)?;
        let host = host.ok_or_else(|| Error::new("Downloads stay on this computer now."))?;
        b.sharing.change_download(b, &host, &id, is_retried)
    })
    .await
}
