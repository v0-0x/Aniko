//! Someone's page on AniList, and what people have been up to there.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Of;
use super::cards::Cards;
use crate::anilist::{
    Activity, Feed, ListEntry, Media, People, Profile, User, activity_address, character_address,
    plain_post, user_address,
};
use crate::backend::Backend;
use crate::server::reply::{Answer, json};

/// How many anime there are next to the activity.
const SHOWN: usize = 6;

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/api/profile", get(profile))
        .route("/api/activity", get(activity))
        .route("/api/activity/{id}/like", post(like))
        .route("/api/people/{id}/follow", post(follow))
}

fn person(user: &User) -> Value {
    json!({"name": user.name, "avatar": user.avatar.large})
}

fn people(people: &People) -> Value {
    json!({
        "count": people.count,
        "hasMore": people.has_more,
        "first": people.first.iter().map(person).collect::<Vec<_>>(),
    })
}

fn describe(profile: &Profile, cards: &Cards, hides_adult: bool) -> Value {
    let (anime, favorites) = (&profile.statistics.anime, &profile.favourites);
    let shown = |media: &[Arc<Media>]| {
        let media = media.iter().filter(|m| !(hides_adult && m.is_adult));
        cards.all(media)
    };
    let characters = favorites.characters.nodes.iter().map(|character| {
        json!({
            "name": character.name.full,
            "image": character.image.large,
            "address": character_address(character.id),
        })
    });
    let genres = anime.genres.iter().map(|g| (&g.genre, g.count));
    json!({
        "id": profile.id,
        "name": profile.name,
        "avatar": profile.avatar.large,
        "banner": profile.banner_image,
        "address": user_address(&profile.name),
        "since": profile.created_at,
        "isOwn": profile.is_own,
        "isFollowed": profile.is_following,
        "isFollower": profile.is_follower,
        "anime": anime.count,
        "episodes": anime.episodes_watched,
        "minutes": anime.minutes_watched,
        "score": anime.mean_score,
        "chapters": profile.statistics.manga.chapters_read,
        "genres": genres.collect::<Vec<_>>(),
        "following": profile.follows.as_ref().map(|f| people(&f.following)),
        "followers": profile.follows.as_ref().map(|f| people(&f.followers)),
        "favorites": {
            "anime": shown(&favorites.anime.nodes),
            "manga": shown(&favorites.manga.nodes),
            "characters": characters.collect::<Vec<_>>(),
        },
    })
}

#[derive(Deserialize)]
struct Who {
    /// Without one it's the user who's logged in.
    name: Option<String>,
    /// Rather ask AniList again than give what it said a moment ago.
    #[serde(default)]
    again: bool,
}

async fn profile(State(backend): Of, Query(ask): Query<Who>) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let name = ask.name.as_deref().filter(|name| !name.is_empty());
        let profile = b.anilist.profile(name, ask.again)?;
        let cards = Cards::new(b);
        let mut all = describe(&profile, &cards, b.settings().ui.hide_adult);
        if profile.is_own {
            let list = b.anilist.list();
            let (watching, completed) = (list.watching(), list.completed());
            let first = |entries: &[&ListEntry]| {
                let entries = entries.iter().take(SHOWN).map(|entry| {
                    let mut card = cards.of(&entry.media);
                    card["finished"] = json!(entry.completed_at.short());
                    card
                });
                entries.collect::<Vec<_>>()
            };
            all["watching"] = first(&watching).into();
            all["completed"] = first(&completed).into();
            all["completedCount"] = completed.len().into();
        }
        Ok(all)
    })
    .await
}

#[derive(Deserialize)]
struct Which {
    /// Whose it is; without one it's of those the user follows.
    user: Option<i64>,
    /// Counted from 1.
    page: Option<u32>,
}

fn describe_activity(activity: &Activity, cards: &Cards) -> Value {
    json!({
        "id": activity.id,
        "what": activity.sentence(),
        "text": plain_post(&activity.text),
        "at": activity.created_at,
        "likes": activity.like_count,
        "isLiked": activity.is_liked,
        "replies": activity.reply_count,
        "user": person(&activity.user),
        "media": activity.media.as_ref().map(|media| cards.of(media)),
        "address": activity_address(activity.id),
    })
}

async fn activity(State(backend): Of, Query(ask): Query<Which>) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let feed = ask.user.map_or(Feed::Following, Feed::Of);
        let hides_adult = b.settings().ui.hide_adult;
        let page = ask.page.unwrap_or(1).max(1);
        let found = b.anilist.activity(feed, page, hides_adult)?;
        let cards = Cards::new(b);
        let items = found.items.iter().map(|a| describe_activity(a, &cards));
        Ok(json!({"items": items.collect::<Vec<_>>(), "hasMore": found.has_more}))
    })
    .await
}

/// Likes an activity, or takes that back.
async fn like(State(backend): Of, Path(id): Path<i64>) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let likes = b.anilist.toggle_like(id)?;
        Ok(json!({"likes": likes.like_count, "isLiked": likes.is_liked}))
    })
    .await
}

/// Follows someone, or stops. Says whether they're followed now.
async fn follow(State(backend): Of, Path(id): Path<i64>) -> Answer<Json<bool>> {
    json(backend, move |b| b.anilist.toggle_follow(id)).await
}
