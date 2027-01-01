//! Rows and grids of anime: home, the lists, the library, and what's on
//! AniList.

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::extract::{Query as Ask, RawQuery, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Of;
use super::cards::Cards;
use crate::anilist::{AiringEpisode, Media, MediaKind, Status, Tag};
use crate::backend::Backend;
use crate::discover::{MANGA, anime_rows, for_row, manga_row, manga_search, picks_address};
use crate::library::{LocalFile, Source};
use crate::recommended;
use crate::searches::{Kept, Query};
use crate::server::reply::{Answer, json};
use crate::settings::HomeRow;
use crate::shelf::{Shelf, ShelfLook};
use crate::util::format::ranges;
use crate::util::unix_now;
use crate::views::{self, Card, Order};

/// The most of the schedule that's asked for at once, in seconds.
const LONGEST_SCHEDULE: i64 = 14 * 86_400;

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/api/home", get(home))
        .route("/api/lists", get(lists))
        .route("/api/library", get(library))
        .route("/api/library/scan", post(scan))
        .route("/api/discover", get(discover))
        .route("/api/discover/picks", get(picks))
        .route("/api/schedule", get(schedule))
        .route("/api/search", get(search))
        .route("/api/tags", get(tags))
        .route("/api/searches", get(kept).post(keep))
        .route(
            "/api/searches/recent",
            post(add_recent).delete(clear_recent),
        )
}

#[derive(Deserialize)]
struct Sorted {
    #[serde(default)]
    order: Order,
}

async fn home(State(backend): Of, Ask(ask): Ask<Sorted>) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let home = views::home(b);
        let cards = Cards::new(b);
        let ui = &b.settings().ui;
        let rows = ui.home_rows().into_iter();
        let rows = rows.filter(|row| ui.shows_on_home(*row)).map(|row| {
            let sorted = |mut items: Vec<&Card>| {
                ask.order.sort(&mut items, ui.title_language);
                cards.mine(items)
            };
            let (kind, items) = match row {
                HomeRow::ToContinue => {
                    let items = home.to_continue.iter();
                    ("continue", items.map(|i| cards.to_continue(i)).collect())
                }
                HomeRow::Reading => ("reading", cards.mine(home.reading())),
                HomeRow::Genres => ("genres", Vec::new()),
                HomeRow::List(status) => ("list", sorted(home.listed(status))),
                HomeRow::Library => ("list", sorted(home.library.iter().collect())),
            };
            json!({"kind": kind, "name": row.name(), "items": items})
        });
        Ok(json!({"rows": rows.collect::<Vec<_>>(), "unknown": home.unknown}))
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
struct Look {
    /// A `ShelfLook`.
    #[serde(default)]
    look: String,
    /// Whose files: `here`, or the id of another computer. Everyone's
    /// without it.
    whose: Option<String>,
}

/// The library as a page has it, or what of it is one computer's.
fn shelf_of(b: &Backend, all: &Arc<Shelf>, source: &Source) -> Arc<Shelf> {
    if *source == Source::All {
        return Arc::clone(all);
    }
    let anime = all.anime.iter();
    let anime = anime.map(|a| (Arc::clone(&a.media), a.entry.clone()));
    Arc::new(Shelf::new(anime, &b.files().of(source)))
}

fn file(file: &LocalFile) -> Value {
    json!({
        "path": file.path,
        "name": file.name(),
        "episode": file.episode,
        "kind": file.kind,
        "size": file.size,
        "resolution": file.parsed.resolution,
    })
}

async fn library(State(backend): Of, Ask(ask): Ask<Look>) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let look: ShelfLook = serde_json::from_str(&ask.look).unwrap_or_default();
        let source = match ask.whose {
            None => Source::All,
            Some(whose) if whose == "here" => Source::Here,
            Some(id) => Source::Host(id),
        };
        let home = views::home(b);
        let (shelf, cards) = (shelf_of(b, &home.shelf, &source), Cards::new(b));
        let hosts = b.sharing.hosts();
        let hosts = hosts.iter();
        let hosts = hosts.map(|host| json!({"id": host.id, "name": host.name}));
        let shown = shelf.shown(&look, "", b.settings().ui.title_language);
        let items = shown.into_iter().map(|i| {
            let anime = &shelf.anime[i];
            let mut card = cards.of(&anime.media);
            // The rows also have the files.
            let files = if look.is_list { &anime.files[..] } else { &[] };
            card["shelf"] = json!({
                "episodes": anime.episodes.len(),
                "ranges": ranges(&anime.episodes),
                "added": anime.added,
                "next": anime.next.as_ref().map(file),
                "files": files.iter().map(file).collect::<Vec<_>>(),
                "isHere": !anime.dir.as_os_str().is_empty(),
                "size": anime.size,
                "unwatched": anime.unwatched,
                "resolutions": anime.resolutions,
                "groups": anime.groups,
                // The other computers it's on.
                "hosts": anime.files.iter().filter_map(|f| Some(&f.host.as_ref()?.name))
                    .collect::<BTreeSet<_>>(),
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
        let library = &b.settings().library;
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
            "unmatched": b.files().unmatched.len(),
            "hosts": hosts.collect::<Vec<_>>(),
            "hasFolders": !library.off && !library.folders.is_empty(),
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

/// What AniList has of a kind.
async fn discover(State(backend): Of, Ask(ask): Ask<Which>) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let rows = match ask.kind {
            MediaKind::Anime => anime_rows(&b.anilist.discover()?),
            MediaKind::Manga => {
                let mut rows = Vec::new();
                for row in MANGA {
                    let found = b.anilist.search(&manga_search(row));
                    // Those that did come are still worth showing.
                    match found {
                        Ok(found) => rows.push(manga_row(row, found.media)),
                        Err(e) if rows.is_empty() => return Err(e),
                        Err(e) => crate::log!("discover: {e}"),
                    }
                }
                rows
            }
        };
        let cards = Shown::new(b);
        let rows = rows.iter().map(|row| {
            json!({"name": row.title, "address": row.address, "items": cards.all(&row.media)})
        });
        Ok(rows.collect())
    })
    .await
}

/// What's recommended for something the user watched, and what's for today's
/// holiday.
async fn picks(State(backend): Of) -> Answer<Json<Value>> {
    json(backend, |b| {
        let cards = Shown::new(b);
        let because = recommended::row(b).map(|row| {
            let items = cards.all(&row.media);
            let media = cards.cards.of(&row.because);
            b.run(move |b| recommended::prepare(b, &row));
            json!({"media": media, "items": items})
        });
        let holiday = b.settings().ui.holiday.now();
        let holiday = holiday.picks().and_then(|(title, params)| {
            let address = picks_address(&params);
            let found = b.anilist.search(&for_row(params)).ok()?;
            Some(json!({"name": title, "address": address, "items": cards.all(&found.media)}))
        });
        Ok(json!({"because": because, "holiday": holiday}))
    })
    .await
}

/// Cards of what the user doesn't mind seeing.
struct Shown {
    cards: Cards,
    hides_adult: bool,
}

impl Shown {
    fn new(backend: &Backend) -> Self {
        Self {
            cards: Cards::new(backend),
            hides_adult: backend.settings().ui.hide_adult,
        }
    }

    fn all(&self, media: &[Arc<Media>]) -> Vec<Value> {
        let media = media.iter();
        self.cards
            .all(media.filter(|media| !(media.is_adult && self.hides_adult)))
    }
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

#[derive(Deserialize)]
struct Recent {
    /// Only this one, instead of all.
    query: Option<String>,
}

async fn clear_recent(State(backend): Of, Ask(which): Ask<Recent>) -> Answer<Json<Value>> {
    change_kept(backend, move |kept| match which.query {
        Some(query) => kept.recent.retain(|r| r.query != query),
        None => kept.recent.clear(),
    })
    .await
}
