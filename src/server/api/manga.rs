//! Manga: what's downloaded, a manga's chapters, and their pages.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::http::header::CACHE_CONTROL;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Of;
use super::cards::Cards;
use super::pictures;
use crate::anilist::{MediaId, MediaKind};
use crate::backend::Backend;
use crate::manga::{self, Job, LOCAL, Match, Place, Position, Start, Volume};
use crate::providers::{Chapter, FoundManga};
use crate::server::guard::Caller;
use crate::server::reply::{Answer, Failure, json, may_delete, work};
use crate::util::{Error, Result};

/// Chapters pages can be asked for of at once, at most.
const MAX_CHAPTERS: usize = 5000;

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/api/manga", get(shelves))
        .route("/api/manga/{id}/cover", get(cover))
        .route("/api/manga/{id}/chapters", get(chapters))
        .route("/api/manga/{id}/search", get(search))
        .route("/api/manga/{id}/match", post(choose))
        .route("/api/manga/{id}/downloads", post(download))
        .route("/api/manga/{id}/cancel", post(cancel))
        .route("/api/manga/{id}/delete", post(delete))
        .route("/api/manga/{id}/reading", get(reading))
        .route("/api/manga/{id}/pages", get(pages))
        .route("/api/manga/{id}/page", get(page))
        .route("/api/manga/{id}/position", post(keep_place))
}

/// The manga that are downloaded, and what's being downloaded.
async fn shelves(State(backend): Of) -> Answer<Json<Value>> {
    json(backend, |b| {
        let cards = Cards::new(b);
        let shelves = manga::shelves(b)?;
        let shelves = shelves.iter().map(|shelf| {
            let series = &shelf.series;
            let id = series.anilist_id;
            let media = b.anilist.known_media(id);
            // Its folder says enough without AniList.
            let mut card = media.map_or_else(
                || {
                    json!({
                        "id": id,
                        "kind": MediaKind::Manga,
                        "title": series.title,
                        "titles": [series.title],
                        "genres": series.genres,
                        "format": series.format,
                    })
                },
                |media| cards.of(&media),
            );
            if shelf.cover.is_some() {
                card["cover"] = format!("/api/manga/{id}/cover").into();
            }
            card["here"] = shelf.count.into();
            card["latest"] = shelf.latest.clone().into();
            card["host"] = shelf.host.as_ref().map(|host| host.name.as_str()).into();
            card
        });
        Ok(json!({
            "shelves": shelves.collect::<Vec<_>>(),
            "jobs": b.manga_downloads.jobs().iter().map(describe_job).collect::<Vec<_>>(),
            "hasProvider": !b.extensions.manga_providers().is_empty(),
        }))
    })
    .await
}

async fn cover(State(backend): Of, Path(id): Path<MediaId>) -> Answer<Response> {
    work(backend, move |b| {
        let shelves = manga::shelves(b)?;
        let shelf = shelves.into_iter().find(|s| s.series.anilist_id == id);
        let cover = shelf.and_then(|shelf| shelf.cover);
        let cover = cover.ok_or_else(|| Failure::missing("It has no cover."))?;
        pictures::answer(std::fs::read(cover)?)
    })
    .await
}

fn describe_job(job: &Job) -> Value {
    let (page, of, error) = match &job.state {
        manga::State::Waiting => (0, 0, None),
        manga::State::Loading { page, of } => (*page, *of, None),
        manga::State::Failed(why) => (0, 0, Some(why)),
    };
    json!({
        "mediaId": job.media_id,
        "provider": job.provider,
        "id": job.chapter.id,
        "chapter": job.chapter.chapter,
        "title": job.chapter.title,
        "isWaiting": job.state == manga::State::Waiting,
        "page": page,
        "of": of,
        "error": error,
    })
}

/// A chapter, and whether it's downloaded.
fn describe(chapter: &Chapter, file: Option<&Volume>) -> Value {
    json!({
        "id": chapter.id,
        "chapter": chapter.chapter,
        "title": chapter.title,
        "scanlator": chapter.scanlator,
        "language": chapter.language,
        "date": chapter.updated_at,
        "pages": file.map(|file| file.pages),
        "size": file.map(|file| file.size),
        // The computer it's on, when that isn't this one.
        "host": file.and_then(|file| Some(&file.host.as_ref()?.name)),
    })
}

fn describe_place(at: Place) -> Value {
    json!({"chapter": at.chapter, "page": at.page})
}

#[derive(Deserialize)]
struct Find {
    /// The one it's read from now on, or that it was read from.
    provider: Option<String>,
    #[serde(default)]
    refresh: bool,
}

async fn chapters(
    State(backend): Of,
    Path(id): Path<MediaId>,
    Query(ask): Query<Find>,
) -> Answer<Json<Value>> {
    json(backend, move |b| {
        if let Some(provider) = &ask.provider {
            manga::choose_provider(&b.db, id, provider)?;
        }
        let provider = manga::provider_for(b, id);
        let found = match &provider {
            Some(provider) => manga::chapters(b, provider, &*b.media(id)?, ask.refresh),
            None => Ok(manga::Found::default()),
        };
        let error = found.as_ref().err().map(|e| e.0.clone());
        let found = found.unwrap_or_default();
        let here = manga::volumes(b, id);
        // Offline, or without a provider: what's downloaded.
        let is_local = found.chapters.is_empty();
        let (shown_by, chapters) = match (is_local, &provider) {
            (false, Some(provider)) => (provider.as_str(), found.chapters),
            _ => (LOCAL, manga::local_chapters(&here)),
        };
        let progress = b.anilist.entry(id).map_or(0, |e| e.progress);
        let position = manga::position(&b.db, id);
        let next = manga::go_on_at(&chapters, shown_by, position.as_ref(), progress);
        let described = chapters.iter().map(|chapter| {
            let file = here.iter().find(|volume| volume.is(chapter, shown_by));
            describe(chapter, file)
        });
        let jobs = b.manga_downloads.jobs();
        let jobs = jobs.iter().filter(|job| job.media_id == id);
        let providers = b.extensions.manga_providers();
        let providers = providers
            .iter()
            .map(|p| json!({"id": p.id(), "name": p.name()}));
        Ok(json!({
            "provider": provider,
            "providers": providers.collect::<Vec<_>>(),
            "shownBy": shown_by,
            "isLocal": is_local,
            "matched": found.matched.map(|m| m.title),
            "error": error,
            "chapters": described.collect::<Vec<_>>(),
            "jobs": jobs.map(describe_job).collect::<Vec<_>>(),
            "next": next.map(describe_place),
        }))
    })
    .await
}

#[derive(Deserialize)]
struct Search {
    provider: String,
    text: String,
}

async fn search(
    State(backend): Of,
    Path(_): Path<MediaId>,
    Query(ask): Query<Search>,
) -> Answer<Json<Vec<FoundManga>>> {
    json(backend, move |b| manga::search(b, &ask.provider, &ask.text)).await
}

#[derive(Deserialize)]
struct Chosen {
    provider: String,
    /// The provider's own.
    id: String,
    title: String,
}

/// Says which of a provider's manga this one is.
async fn choose(
    State(backend): Of,
    Path(id): Path<MediaId>,
    Json(chosen): Json<Chosen>,
) -> Answer<Json<()>> {
    json(backend, move |b| {
        let found = Match {
            id: chosen.id,
            title: chosen.title,
            score: 1.0,
        };
        manga::save_match(&b.db, &chosen.provider, id, &found)?;
        b.db.forget_cached(&manga::chapters_key(&chosen.provider, id))
    })
    .await
}

// --- downloads --------------------------------------------------------------------------

#[derive(Deserialize)]
struct Chapters {
    provider: String,
    ids: Vec<String>,
}

/// A provider's chapters by their ids: what's known here, and not what the
/// page says, tells what they are.
fn chapters_of(
    backend: &Backend,
    id: MediaId,
    provider: &str,
    ids: &[String],
) -> Result<Vec<Chapter>> {
    let mut chapters = match provider {
        LOCAL => manga::local_chapters(&manga::volumes(backend, id)),
        _ => manga::chapters(backend, provider, &*backend.media(id)?, false)?.chapters,
    };
    chapters.retain(|chapter| ids.contains(&chapter.id));
    if chapters.is_empty() {
        return Err(Error::new("That chapter isn't there any more."));
    }
    Ok(chapters)
}

async fn download(
    State(backend): Of,
    Path(id): Path<MediaId>,
    Json(ask): Json<Chapters>,
) -> Answer<Json<usize>> {
    if ask.ids.len() > MAX_CHAPTERS {
        let text = "That's too many chapters at once.";
        return Err(Failure::new(StatusCode::BAD_REQUEST, text));
    }
    json(backend, move |b| {
        let chapters = chapters_of(b, id, &ask.provider, &ask.ids)?;
        Ok(manga::download(b, id, &ask.provider, chapters))
    })
    .await
}

/// Cancels downloads, or forgets those that failed.
async fn cancel(
    State(backend): Of,
    Path(id): Path<MediaId>,
    Json(ask): Json<Chapters>,
) -> Json<()> {
    for job in backend.manga_downloads.jobs() {
        let is_asked_for = job.media_id == id && job.provider == ask.provider;
        if is_asked_for && ask.ids.contains(&job.chapter.id) {
            backend.manga_downloads.remove(&job);
        }
    }
    Json(())
}

/// Deletes downloaded chapters.
async fn delete(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Path(id): Path<MediaId>,
    Json(ask): Json<Chapters>,
) -> Answer<Json<()>> {
    may_delete(caller, &backend)?;
    json(backend, move |b| {
        let library = manga::library(&b.settings().manga);
        let here = library.chapters(id);
        for chapter in chapters_of(b, id, &ask.provider, &ask.ids)? {
            let is_it = |volume: &&Volume| volume.is(&chapter, &ask.provider);
            if let Some(volume) = here.iter().find(is_it) {
                library.delete(id, &volume.path)?;
            }
        }
        b.changed();
        Ok(())
    })
    .await
}

// --- reading -------------------------------------------------------------------------------

#[derive(Deserialize)]
struct Open {
    /// Both, or where reading stopped.
    provider: Option<String>,
    chapter: Option<String>,
}

async fn reading(
    State(backend): Of,
    Path(id): Path<MediaId>,
    Query(ask): Query<Open>,
) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let start = match (ask.provider, ask.chapter) {
            (Some(provider), Some(id)) => Start::Chapter { provider, id },
            _ => Start::GoOn,
        };
        let reading = manga::start_reading(b, id, &start)?;
        let chapters = reading.chapters.iter();
        Ok(json!({
            "provider": reading.provider,
            "chapters": chapters.map(|c| describe(c, None)).collect::<Vec<_>>(),
            "at": describe_place(reading.at),
        }))
    })
    .await
}

#[derive(Deserialize)]
struct Sheet {
    provider: String,
    chapter: String,
    /// From 0.
    #[serde(default)]
    page: usize,
}

impl Sheet {
    fn all(&self, backend: &Arc<Backend>, id: MediaId) -> Result<Vec<manga::Page>> {
        let ids = std::slice::from_ref(&self.chapter);
        let chapters = chapters_of(backend, id, &self.provider, ids)?;
        manga::pages(backend, &self.provider, id, &chapters[0])
    }
}

/// How many pages a chapter has. It's being read from now on.
async fn pages(
    State(backend): Of,
    Path(id): Path<MediaId>,
    Query(ask): Query<Sheet>,
) -> Answer<Json<usize>> {
    json(backend, move |b| {
        let count = ask.all(b, id)?.len();
        b.started_reading(id);
        Ok(count)
    })
    .await
}

async fn page(
    State(backend): Of,
    Path(id): Path<MediaId>,
    Query(ask): Query<Sheet>,
) -> Answer<Response> {
    work(backend, move |b| {
        let pages = ask.all(b, id)?;
        let page = pages.get(ask.page);
        let page = page.ok_or_else(|| Failure::missing("The chapter has no such page."))?;
        let mut answer = pictures::answer(page.load()?)?;
        let keep = axum::http::HeaderValue::from_static("private, max-age=3600");
        answer.headers_mut().insert(CACHE_CONTROL, keep);
        Ok(answer)
    })
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Read {
    #[serde(flatten)]
    position: Position,
    /// The chapter was read to its end.
    #[serde(default)]
    is_at_end: bool,
}

async fn keep_place(
    State(backend): Of,
    Path(id): Path<MediaId>,
    Json(read): Json<Read>,
) -> Answer<Json<()>> {
    json(backend, move |b| {
        let number = manga::number(&read.position.chapter).map_or(0, |n| n.floor() as i32);
        manga::save_position(&b.db, id, read.position)?;
        if read.is_at_end && number > 0 {
            b.mark_read(id, number);
        }
        Ok(())
    })
    .await
}
