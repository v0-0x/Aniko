//! The user's anime in numbers.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::routing::get;
use axum::{Json, Router};
use chrono::{Datelike, Local};
use serde_json::{Value, json};

use super::Of;
use super::cards::Cards;
use crate::anilist::{MediaId, MediaKind};
use crate::backend::Backend;
use crate::history::Watched;
use crate::server::reply::{Answer, json};
use crate::stats::{self, Review, TOP_ANIME, Tally, completed_on};

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/api/stats", get(all))
        .route("/api/stats/{year}", get(year))
}

fn tally(tally: &Tally) -> Value {
    json!({"episodes": tally.episodes, "minutes": tally.minutes})
}

async fn all(State(backend): Of) -> Answer<Json<Value>> {
    json(backend, |b| {
        let finished = b.settings().playback.completion_threshold;
        let list = stats::of_list(&b.anilist.list());
        let months = stats::months(&b.history.all(), 12, finished);
        let months = months.iter().map(|(month, watched)| {
            json!({"month": month.format("%Y-%m").to_string(), "watched": tally(watched)})
        });
        let by_status = list.by_status.iter();
        let by_status = by_status.map(|(status, count)| (status.label(MediaKind::Anime), count));
        Ok(json!({
            "anime": list.anime,
            "completed": list.completed,
            "episodes": list.episodes,
            "minutes": list.minutes,
            "genres": list.genres,
            "byStatus": by_status.collect::<Vec<_>>(),
            "months": months.collect::<Vec<_>>(),
            "thisYear": Local::now().year(),
        }))
    })
    .await
}

/// A year in review.
async fn year(State(backend): Of, Path(year): Path<i32>) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let finished = b.settings().playback.completion_threshold;
        let review = stats::year(&b.history.all(), year, finished);
        let shown = Review::new(review, b.anilist.list(), year);
        let review = &shown.review;
        let mut ids: Vec<MediaId> = review
            .anime
            .iter()
            .take(TOP_ANIME)
            .map(|(id, _)| *id)
            .collect();
        ids.extend(
            [&review.first, &review.last]
                .into_iter()
                .flatten()
                .map(|w| w.media_id),
        );
        ids.extend(review.busiest.map(|day| day.anime));
        let media = b.anilist.media_batch(&ids);
        let cards = Cards::new(b);
        let card = |id: MediaId| media.get(&id).map(|media| cards.of(media));
        let watched = |watched: &Option<Watched>| {
            watched.map(
                |w| json!({"media": card(w.media_id), "episode": w.episode, "at": w.updated_at}),
            )
        };
        let anime = review.anime.iter().take(TOP_ANIME);
        let scored = shown.scored.iter().map(|entry| {
            json!({
                "media": cards.of(&entry.media),
                "score": entry.score,
                "completed": completed_on(entry, year),
            })
        });
        Ok(json!({
            "years": shown.years,
            "other": shown.other,
            "isEmpty": shown.is_empty(),
            "completed": shown.has_dates.then_some(shown.completed),
            "genres": shown.genres,
            "scored": scored.collect::<Vec<_>>(),
            "total": tally(&review.total),
            "days": review.days,
            "months": review.months.iter().map(tally).collect::<Vec<_>>(),
            "busiest": review.busiest.map(|day| json!({
                "date": day.date.to_string(),
                "total": tally(&day.total),
                "media": card(day.anime),
            })),
            "first": watched(&review.first),
            "last": watched(&review.last),
            "count": review.anime.len(),
            "anime": anime
                .map(|(id, total)| json!({"media": card(*id), "total": tally(total)}))
                .collect::<Vec<_>>(),
        }))
    })
    .await
}
