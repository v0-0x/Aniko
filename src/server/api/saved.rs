//! What's saved on this device of other computers' libraries.

use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::State;
use axum::routing::get;
use axum::{Extension, Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Of;
use super::cards::Cards;
use crate::backend::Backend;
use crate::episodes;
use crate::library::Kind;
use crate::saved::{self, Item, Status};
use crate::server::guard::Caller;
use crate::server::reply::{Answer, json, only_here};
use crate::util::format::file_size;

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/api/saved", get(all).post(add).delete(remove))
        .route("/api/saved/now", get(now))
}

fn describe(b: &Backend, cards: &Cards, item: &Item) -> Value {
    let file = &item.file;
    let (id, episode) = (file.media_id, file.episode);
    let is_episode = file.kind == Kind::Main && episode > 0;
    let watched = b.history.of(id).get(&episode).copied();
    let watched = watched.filter(|_| is_episode).unwrap_or_default();
    let enough = b.settings().playback.completion_threshold;
    let entry = item.media.as_ref().and_then(|media| cards.entry(media));
    let is_listed = entry.is_some_and(|entry| entry.progress >= episode);
    let known = episodes::known(&b.db, id);
    let about = known.as_ref().and_then(|known| known.get(episode));
    let about = about.filter(|_| is_episode);
    json!({
        "path": file.path,
        "name": file.name(),
        "media": item.media.as_ref().map(|media| cards.of(media)),
        "episode": if is_episode { episode } else { 0 },
        "title": about.map(|about| &about.title),
        "image": about.map(|about| &about.image),
        "size": item.size(),
        "soFar": item.so_far,
        "speed": item.speed,
        "host": item.host,
        // One that doesn't share any more isn't waited for.
        "isAway": !b.sharing.is_there(item.host_id()).unwrap_or(true),
        "status": item.status,
        "error": item.error,
        "isWatched": is_episode && (is_listed || watched.share() >= enough),
        "progress": if watched.resume_at() > 0.0 { watched.share() } else { 0.0 },
        "resumeAt": watched.resume_at(),
    })
}

async fn all(State(backend): Of) -> Answer<Json<Value>> {
    json(backend, |b| {
        let cards = Cards::new(b);
        let mut items = b.saved.all();
        let used: u64 = items.iter().map(|item| item.so_far).sum();
        // What parental controls hide still takes its room.
        items.retain(|item| b.anilist.is_allowed(item.file.media_id));
        Ok(json!({
            "items": items.iter().map(|item| describe(b, &cards, item)).collect::<Vec<_>>(),
            "used": used,
            "free": b.saved.free(),
            "removesWatched": b.settings().sharing.remove_watched,
        }))
    })
    .await
}

#[derive(Deserialize)]
struct Paths {
    paths: Vec<PathBuf>,
}

async fn add(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Json(ask): Json<Paths>,
) -> Answer<Json<()>> {
    only_here(caller)?;
    json(backend, move |b| saved::add(b, &ask.paths)).await
}

async fn remove(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Json(ask): Json<Paths>,
) -> Answer<Json<()>> {
    only_here(caller)?;
    json(backend, move |b| saved::remove(b, &ask.paths)).await
}

/// What a notification says about what's being saved, while something is.
async fn now(State(backend): Of) -> Answer<Json<Value>> {
    json(backend, |b| {
        let all = b.saved.all();
        let left = |i: &&Item| matches!(i.status, Status::Waiting | Status::Saving);
        let left: Vec<&Item> = all.iter().filter(left).collect();
        let Some(item) = left.iter().find(|item| item.status == Status::Saving) else {
            let host = left
                .first()
                .map(|item| format!("Waiting for {}", item.host));
            return Ok(json!({ "isSaving": false, "isWaiting": host.is_some(), "title": host }));
        };
        let language = b.settings().ui.title_language;
        let title = item.media.as_ref().map(|media| media.title(language));
        let name = match (title, item.file.episode) {
            (Some(title), 0) => title.to_owned(),
            (Some(title), episode) => format!("{title}, episode {episode}"),
            (None, _) => item.file.name(),
        };
        let size = |bytes: u64| file_size(i64::try_from(bytes).unwrap_or(i64::MAX));
        let more = match left.len() - 1 {
            0 => String::new(),
            n => format!(" · {n} more after it"),
        };
        Ok(json!({
            "isSaving": true,
            "title": format!("Saving {name}"),
            "text": format!("{} of {}{more}", size(item.so_far), size(item.size())),
            "percent": item.so_far * 100 / item.size().max(1),
        }))
    })
    .await
}
