//! Playlists, and what the user puts in them.

use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::routing::{delete, get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;

use super::Of;
use crate::anilist::MediaId;
use crate::backend::Backend;
use crate::episodes;
use crate::online::{self, Via};
use crate::playlists::{self, Item, Playlist};
use crate::server::guard::Caller;
use crate::server::reply::{Answer, json, may_delete};
use crate::settings::StreamMode;
use crate::util::Result;

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/api/playlists", get(all).post(create))
        .route("/api/playlists/{id}", post(rename).delete(remove))
        .route("/api/playlists/{id}/items", post(add))
        .route("/api/playlists/{id}/items/{index}", delete(remove_item))
        .route("/api/playlists/{id}/move", post(move_item))
}

async fn all(State(backend): Of) -> Answer<Json<Vec<Playlist>>> {
    json(backend, |b| Ok(playlists::all(&b.db))).await
}

/// An episode to put in a playlist: online if it says where, otherwise its
/// file if there's one.
#[derive(Deserialize)]
struct Episode {
    id: MediaId,
    episode: i32,
    provider: Option<String>,
    #[serde(default)]
    mode: StreamMode,
}

impl Episode {
    fn into_item(self, backend: &Backend) -> Result<Item> {
        let (id, episode) = (self.id, self.episode);
        let media = backend.media(id)?;
        let title = media.title(backend.settings().ui.title_language);
        let info = episodes::known(&backend.db, id);
        let info = info.as_ref().and_then(|info| info.get(episode));
        let image = info.map(|i| &*i.image).filter(|image| !image.is_empty());
        let image = image.unwrap_or(media.banner());
        let files = backend.files();
        let file: Option<PathBuf> = files.episode(id, episode).map(|f| f.path.clone());
        Ok(match (self.provider, file) {
            (Some(provider), _) => {
                let via = Via {
                    provider,
                    mode: self.mode,
                };
                Item::online(id, episode, title, image, &via)
            }
            (None, Some(path)) => Item::local(id, episode, title, image, &path),
            // Then as the anime is watched online.
            (None, None) => {
                let via = online::via_for(backend, id);
                Item::online(id, episode, title, image, &via)
            }
        })
    }
}

fn items(backend: &Backend, episodes: Vec<Episode>) -> Result<Vec<Item>> {
    let items = episodes.into_iter().map(|e| e.into_item(backend));
    items.collect()
}

#[derive(Deserialize)]
struct New {
    name: String,
    #[serde(default)]
    episodes: Vec<Episode>,
}

async fn create(State(backend): Of, Json(new): Json<New>) -> Answer<Json<Playlist>> {
    json(backend, move |b| {
        playlists::create(&b.db, &new.name, items(b, new.episodes)?)
    })
    .await
}

#[derive(Deserialize)]
struct Name {
    name: String,
}

async fn rename(
    State(backend): Of,
    Path(id): Path<String>,
    Json(new): Json<Name>,
) -> Answer<Json<Playlist>> {
    json(backend, move |b| playlists::rename(&b.db, &id, &new.name)).await
}

async fn remove(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
) -> Answer<Json<()>> {
    may_delete(caller, &backend)?;
    json(backend, move |b| playlists::delete(&b.db, &id)).await
}

async fn add(
    State(backend): Of,
    Path(id): Path<String>,
    Json(episodes): Json<Vec<Episode>>,
) -> Answer<Json<Playlist>> {
    json(backend, move |b| {
        playlists::add(&b.db, &id, items(b, episodes)?)
    })
    .await
}

async fn remove_item(
    State(backend): Of,
    Path((id, index)): Path<(String, usize)>,
) -> Answer<Json<Playlist>> {
    json(backend, move |b| playlists::remove(&b.db, &id, index)).await
}

#[derive(Deserialize)]
struct Move {
    from: usize,
    to: usize,
}

async fn move_item(
    State(backend): Of,
    Path(id): Path<String>,
    Json(ask): Json<Move>,
) -> Answer<Json<Playlist>> {
    json(backend, move |b| {
        playlists::move_item(&b.db, &id, ask.from, ask.to)
    })
    .await
}
