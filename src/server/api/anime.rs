//! An anime's or a manga's page, and where it is on the user's list.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Of;
use super::cards::Cards;
use crate::anilist::{EntryUpdate, Media, MediaId, MediaKind};
use crate::backend::Backend;
use crate::episodes;
use crate::filler::{self, Filler};
use crate::server::reply::{Answer, json};
use crate::util::Result;
use crate::util::format::{plain_text, sentence};
use crate::views::{self, EpisodeView};
use crate::watch_order::{self, Edit, Entry, WatchOrder};

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/api/media/{id}", get(media))
        .route("/api/anime/{id}/episodes", get(episode_list))
        .route("/api/anime/{id}/filler", get(find_filler))
        .route("/api/anime/{id}/order", get(order).post(change_order))
        .route("/api/anime/{id}/hide", post(hide))
        .route("/api/entry", post(update))
        .route("/api/entry/{id}", delete(remove))
        .route("/api/entry/{id}/finished", post(finished))
}

#[derive(Deserialize)]
pub struct Refresh {
    /// Rather look it up again than give what's known.
    #[serde(default)]
    pub refresh: bool,
}

/// What it is, and what's like it.
async fn media(
    State(backend): Of,
    Path(id): Path<MediaId>,
    Query(ask): Query<Refresh>,
) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let known = || {
            b.anilist
                .known_details(id)
                .or_else(|| b.anilist.known_media(id))
        };
        let media = match b.anilist.details(id, ask.refresh) {
            Ok(media) => media,
            // Offline, what's known has to do.
            Err(e) => known().ok_or(e)?,
        };
        Ok(describe(&Cards::new(b), &media))
    })
    .await
}

fn describe(cards: &Cards, media: &Media) -> Value {
    let studios = media.studios.nodes.iter().map(|studio| &*studio.name);
    let studios: Vec<_> = studios.collect();
    let date = media.start_date;
    let started = match (date.year, date.month, date.day) {
        (Some(year), Some(month), Some(day)) => format!("{year}-{month:02}-{day:02}"),
        (Some(year), ..) => year.to_string(),
        _ => String::new(),
    };
    let length = media.duration.map(|minutes| format!("{minutes} minutes"));
    let is_manga = media.kind() == MediaKind::Manga;
    let mut facts = vec![
        ("Studio", studios.join(", ")),
        ("Source", sentence(&media.source)),
        ("Episode length", length.unwrap_or_default()),
        (
            if is_manga {
                "Started"
            } else {
                "Started airing"
            },
            started,
        ),
        ("On people's lists", media.popularity.to_string()),
    ];
    facts.retain(|(_, value)| !value.is_empty());
    let related = media.relations.edges.iter().filter_map(|edge| {
        let mut card = cards.of(edge.node.as_ref()?);
        card["relation"] = sentence(&edge.relation_type).into();
        Some(card)
    });
    let similar = media.recommendations.nodes.iter();
    let similar = similar.filter_map(|n| n.media_recommendation.as_ref());
    let characters = media.characters.edges.iter().map(|edge| {
        json!({
            "name": edge.node.name.full,
            "image": edge.node.image.large,
            "role": sentence(&edge.role),
            "voice": edge.voice_actors.first().map(|voice| &voice.name.full),
        })
    });
    let mut all = cards.of(media);
    all["description"] = plain_text(&media.description).into();
    all["facts"] = json!(facts);
    all["malId"] = json!(media.id_mal);
    all["related"] = related.collect();
    all["similar"] = cards.all(similar).into();
    all["characters"] = characters.collect();
    all
}

pub fn describe_episode(episode: &EpisodeView) -> Value {
    json!({
        "number": episode.number,
        "title": episode.title,
        "image": episode.image,
        "summary": episode.summary,
        "date": episode.air_date,
        "runtime": episode.runtime,
        "isHere": episode.file.is_some(),
        "isWatched": episode.is_watched,
        "hasAired": episode.has_aired,
        "progress": episode.progress,
    })
}

async fn episode_list(State(backend): Of, Path(id): Path<MediaId>) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let media = b.media(id)?;
        // Without their names and pictures there are still the numbers.
        let info = episodes::fetch(&b.db, id);
        let info = info.or_else(|e| episodes::known(&b.db, id).ok_or(e));
        let view = views::entry(b, media, &info.unwrap_or_default());
        let others = view.others.iter();
        let others = others.map(|file| json!({"name": file.name(), "path": file.path}));
        Ok(json!({
            "episodes": view.episodes.iter().map(describe_episode).collect::<Vec<_>>(),
            "others": others.collect::<Vec<_>>(),
            "next": view.next,
        }))
    })
    .await
}

async fn find_filler(State(backend): Of, Path(id): Path<MediaId>) -> Answer<Json<Filler>> {
    json(backend, move |b| {
        let media = b.media(id)?;
        let has_titles = !media.is_movie() && media.id_mal.is_some();
        Ok(match has_titles {
            true => filler::fetch(&b.db, &media),
            false => Filler::default(),
        })
    })
    .await
}

// --- the watch order --------------------------------------------------------------

fn describe_order(cards: &Cards, order: &WatchOrder) -> Value {
    let all = |entries: &[Entry]| {
        let entries = entries.iter().map(|entry| {
            json!({
                "media": cards.of(&entry.media),
                "part": entry.part.name(),
                "isByDate": entry.is_by_date,
                "isUnsure": entry.is_unsure,
                "isHidden": entry.is_hidden,
            })
        });
        entries.collect::<Vec<_>>()
    };
    json!({
        "story": all(&order.story),
        "release": all(&order.release),
        "extras": all(&order.extras),
        "isPartial": order.is_partial,
        "isEdited": order.is_edited,
    })
}

async fn order(
    State(backend): Of,
    Path(id): Path<MediaId>,
    Query(ask): Query<Refresh>,
) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let order = watch_order::find(b, id, ask.refresh)?;
        Ok(describe_order(&Cards::new(b), &order))
    })
    .await
}

/// Keeps the user's own order; `null` goes back to the one that's found.
async fn change_order(
    State(backend): Of,
    Path(id): Path<MediaId>,
    Json(edit): Json<Option<Edit>>,
) -> Answer<Json<Value>> {
    json(backend, move |b| {
        watch_order::find(b, id, false)?.save_edit(&b.db, edit.as_ref())?;
        let order = watch_order::find(b, id, false)?;
        Ok(describe_order(&Cards::new(b), &order))
    })
    .await
}

// --- the list -----------------------------------------------------------------------

/// Changes the list, and sends that to AniList after.
async fn change_list<T: Serialize + Send + 'static>(
    backend: Arc<Backend>,
    change: impl FnOnce(&Backend) -> Result<T> + Send + 'static,
) -> Answer<Json<T>> {
    json(backend, move |b| {
        let result = change(b)?;
        b.changed();
        b.run(|b| {
            if let Err(e) = b.anilist.send_queued() {
                crate::log!("anilist: {e}");
            }
        });
        Ok(result)
    })
    .await
}

async fn update(State(backend): Of, Json(update): Json<EntryUpdate>) -> Answer<Json<()>> {
    change_list(backend, move |b| {
        // It may be one that's only known from a search.
        b.media(update.media_id)?;
        b.anilist.update(update)
    })
    .await
}

async fn remove(State(backend): Of, Path(id): Path<MediaId>) -> Answer<Json<()>> {
    change_list(backend, move |b| b.anilist.remove(id)).await
}

#[derive(Deserialize)]
struct Number {
    number: i32,
}

/// An episode was watched, or a chapter read.
async fn finished(
    State(backend): Of,
    Path(id): Path<MediaId>,
    Json(done): Json<Number>,
) -> Answer<Json<bool>> {
    change_list(backend, move |b| {
        b.media(id)?;
        b.anilist.finished_episode(id, done.number)
    })
    .await
}

/// Takes it off "Continue watching" while it's at this episode.
async fn hide(
    State(backend): Of,
    Path(id): Path<MediaId>,
    Json(at): Json<Number>,
) -> Answer<Json<()>> {
    json(backend, move |b| {
        views::hide_from_continue(b, id, at.number)
    })
    .await
}
