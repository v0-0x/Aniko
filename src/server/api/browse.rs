//! Rows and grids of anime: home, the lists, the library, and what's on
//! AniList.

use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Query as Ask, RawQuery, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Of;
use super::cards::Cards;
use crate::anilist::{AiringEpisode, MediaId, MediaKind, Status, Tag};
use crate::backend::Backend;
use crate::library::{LocalFile, Numbering};
use crate::searches::{Kept, Query};
use crate::server::reply::{Answer, json};
use crate::settings::HomeRow;
use crate::shelf::ShelfLook;
use crate::util::format::ranges;
use crate::util::{Result, unix_now};
use crate::views::{self, Card, Order};

/// The most of the schedule that's asked for at once, in seconds.
const LONGEST_SCHEDULE: i64 = 14 * 86_400;

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/api/home", get(home))
        .route("/api/lists", get(lists))
        .route("/api/library", get(library))
        .route("/api/library/scan", post(scan))
        .route("/api/library/match", post(match_files))
        .route("/api/library/ignore", post(ignore_files))
        .route("/api/discover", get(discover))
        .route("/api/schedule", get(schedule))
        .route("/api/search", get(search))
        .route("/api/tags", get(tags))
        .route("/api/searches", get(kept).post(keep))
        .route(
            "/api/searches/recent",
            post(add_recent).delete(clear_recent),
        )
}

async fn home(State(backend): Of) -> Answer<Json<Value>> {
    json(backend, |b| {
        let home = views::home(b);
        let cards = Cards::new(b);
        let ui = &b.settings().ui;
        let rows = ui.home_rows().into_iter();
        let rows = rows.filter(|row| ui.shows_on_home(*row)).map(|row| {
            let list = |status| home.lists.get(&status).into_iter().flatten();
            let of_list = |status| match status {
                Status::Current => cards.mine(list(status).chain(list(Status::Repeating))),
                _ => cards.mine(list(status)),
            };
            let (kind, items) = match row {
                HomeRow::ToContinue => {
                    let items = home.to_continue.iter();
                    ("continue", items.map(|i| cards.to_continue(i)).collect())
                }
                HomeRow::Reading => ("reading", cards.mine(home.reading())),
                HomeRow::Genres => ("genres", Vec::new()),
                HomeRow::List(status) => ("list", of_list(status)),
                HomeRow::Library => {
                    let others = home.library.iter().filter(|card| card.entry.is_none());
                    ("list", cards.mine(others))
                }
            };
            json!({"kind": kind, "name": row.name(), "items": items})
        });
        Ok(rows.collect())
    })
    .await
}

#[derive(Deserialize)]
struct Which {
    #[serde(default)]
    kind: MediaKind,
    #[serde(default)]
    order: Order,
}

async fn lists(State(backend): Of, Ask(ask): Ask<Which>) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let home = views::home(b);
        let cards = Cards::new(b);
        let lists = match ask.kind {
            MediaKind::Anime => &home.lists,
            MediaKind::Manga => &home.manga,
        };
        let language = b.settings().ui.title_language;
        let lists = Status::ALL.into_iter().map(|status| {
            let mut items: Vec<&Card> = lists.get(&status).into_iter().flatten().collect();
            ask.order.sort(&mut items, language);
            json!({
                "status": status,
                "name": status.label(ask.kind),
                "items": cards.mine(items),
            })
        });
        Ok(lists.collect())
    })
    .await
}

#[derive(Deserialize)]
struct Shown {
    /// A `ShelfLook`.
    #[serde(default)]
    look: String,
}

async fn library(State(backend): Of, Ask(ask): Ask<Shown>) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let look: ShelfLook = serde_json::from_str(&ask.look).unwrap_or_default();
        let home = views::home(b);
        let (shelf, cards, files) = (&home.shelf, Cards::new(b), b.files());
        let shown = shelf.shown(&look, "", b.settings().ui.title_language);
        let items = shown.into_iter().map(|i| {
            let anime = &shelf.anime[i];
            let mut card = cards.of(&anime.media);
            card["shelf"] = json!({
                "size": anime.size,
                "unwatched": anime.unwatched,
                "resolutions": anime.resolutions,
                "groups": anime.groups,
            });
            card
        });
        let new = shelf.new.iter().map(|batch| {
            json!({
                "media": cards.of(&batch.media),
                "episodes": ranges(&batch.episodes),
                "isOne": batch.episodes.len() == 1,
                "added": batch.added,
                "path": batch.play.path,
                "isWatched": batch.is_watched,
            })
        });
        let unmatched = files.unmatched.iter().map(|file| {
            let folder = file.dir();
            let name = folder.file_name().unwrap_or(folder.as_os_str());
            json!({
                "path": file.path,
                "name": file.name(),
                "folder": name.to_string_lossy(),
                "title": file.parsed.title,
            })
        });
        Ok(json!({
            "items": items.collect::<Vec<_>>(),
            "new": new.collect::<Vec<_>>(),
            "lists": shelf.lists(&look),
            "list": shelf.list(&look),
            "formats": shelf.formats(&look),
            "format": shelf.format(&look),
            "anime": shelf.anime.len(),
            "episodes": shelf.episodes(),
            "size": shelf.size(),
            "unmatched": unmatched.collect::<Vec<_>>(),
            "hasFolders": !b.settings().library.folders.is_empty(),
        }))
    })
    .await
}

#[derive(Deserialize)]
struct Scan {
    /// Also match everything again.
    #[serde(default)]
    full: bool,
}

async fn scan(State(backend): Of, Json(scan): Json<Scan>) -> Json<()> {
    backend.scan(scan.full);
    Json(())
}

#[derive(Deserialize)]
struct Files {
    paths: Vec<PathBuf>,
    /// The anime they're of.
    #[serde(default)]
    id: MediaId,
}

impl Files {
    /// Those of them that are in the library.
    fn known(&self, backend: &Backend) -> Result<Vec<LocalFile>> {
        let all = backend.library.all()?.into_iter();
        Ok(all.filter(|f| self.paths.contains(&f.path)).collect())
    }
}

async fn match_files(State(backend): Of, Json(asked): Json<Files>) -> Answer<Json<()>> {
    json(backend, move |b| {
        let (files, media) = (asked.known(b)?, b.anilist.details(asked.id, false)?);
        let numbering = Numbering::suggest(&files, &media);
        b.match_files(files, media, numbering);
        Ok(())
    })
    .await
}

async fn ignore_files(State(backend): Of, Json(asked): Json<Files>) -> Answer<Json<()>> {
    json(backend, move |b| {
        b.ignore_files(asked.known(b)?);
        Ok(())
    })
    .await
}

async fn discover(State(backend): Of) -> Answer<Json<Value>> {
    json(backend, |b| {
        let found = b.anilist.discover()?;
        let cards = Cards::new(b);
        let row = |name: &str, media| json!({"name": name, "items": cards.all(media)});
        Ok(json!([
            row("Trending now", &found.trending),
            row("Popular this season", &found.this_season),
            row("Next season", &found.next_season),
            row("Most popular", &found.popular),
            row("Highest rated", &found.top_rated),
        ]))
    })
    .await
}

#[derive(Deserialize)]
struct Between {
    start: i64,
    end: i64,
}

async fn schedule(State(backend): Of, Ask(ask): Ask<Between>) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let end = ask.end.min(ask.start.saturating_add(LONGEST_SCHEDULE));
        let cards = Cards::new(b);
        let hides_adult = b.settings().ui.hide_adult;
        let airing = b.anilist.schedule(ask.start, end)?;
        let show = |airing: &AiringEpisode| {
            let media = airing.media.as_ref();
            let media = media.filter(|m| !(hides_adult && m.is_adult))?;
            Some(json!({
                "at": airing.airing_at,
                "episode": airing.episode,
                "media": cards.of(media),
            }))
        };
        Ok(airing.iter().filter_map(show).collect())
    })
    .await
}

// --- searching ------------------------------------------------------------------

#[derive(Deserialize)]
struct PageNumber {
    page: Option<u32>,
}

/// The query is as [`Query::address`] writes it, with the page to give.
async fn search(
    State(backend): Of,
    RawQuery(address): RawQuery,
    Ask(at): Ask<PageNumber>,
) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let query = Query::from_address(&address.unwrap_or_default());
        let hides_adult = b.settings().ui.hide_adult;
        let params = query.params(hides_adult, at.page.unwrap_or(1).max(1));
        let found = b.anilist.search(&params)?;
        Ok(json!({
            "items": Cards::new(b).all(&found.media),
            "hasMore": found.page_info.has_next_page,
        }))
    })
    .await
}

async fn tags(State(backend): Of) -> Answer<Json<Vec<Tag>>> {
    json(backend, |b| {
        let mut tags = b.anilist.tags()?;
        if b.settings().ui.hide_adult {
            tags.retain(|tag| !tag.is_adult);
        }
        Ok(tags)
    })
    .await
}

fn describe(kept: &Kept) -> Value {
    let name = |query: &str| Query::from_address(query).name();
    let recent = kept.recent.iter();
    let recent = recent.map(|r| json!({"name": name(&r.query), "query": r.query}));
    json!({"saved": kept.saved, "recent": recent.collect::<Vec<_>>()})
}

async fn kept(State(backend): Of) -> Answer<Json<Value>> {
    json(backend, |b| Ok(describe(&Kept::load(&b.db)))).await
}

#[derive(Deserialize)]
struct Search {
    query: String,
}

async fn change_kept(
    backend: Arc<Backend>,
    change: impl FnOnce(&mut Kept) + Send + 'static,
) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let mut kept = Kept::load(&b.db);
        change(&mut kept);
        kept.save(&b.db)?;
        Ok(describe(&kept))
    })
    .await
}

/// Saves a search, or doesn't any more.
async fn keep(State(backend): Of, Json(search): Json<Search>) -> Answer<Json<Value>> {
    let query = Query::from_address(&search.query);
    change_kept(backend, move |kept| kept.toggle(&query, unix_now())).await
}

async fn add_recent(State(backend): Of, Json(search): Json<Search>) -> Answer<Json<Value>> {
    let query = Query::from_address(&search.query);
    change_kept(backend, move |kept| kept.add_recent(&query, unix_now())).await
}

async fn clear_recent(State(backend): Of) -> Answer<Json<Value>> {
    change_kept(backend, |kept| kept.recent.clear()).await
}
