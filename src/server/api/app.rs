//! What the page itself needs, whatever it shows: how it looks, who's logged
//! in, and whether something changed.

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::http::header::SET_COOKIE;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Of, themes};
use crate::anilist::{MediaKind, user_address};
use crate::backend::Backend;
use crate::notifications::{self, List, News};
use crate::player::outside::Now;
use crate::searches;
use crate::server::guard::{Caller, LOGIN};
use crate::server::login::{COOKIE, is_same};
use crate::server::reply::{Answer, Failure, json, only_here, work};
use crate::settings::Holiday;
use crate::theme::Theme;
use crate::util::Error;

/// Whoever guesses passwords waits this long for every one.
const WRONG_PASSWORD_WAIT: Duration = Duration::from_secs(1);
/// How long a device needn't give the password again, in seconds.
const REMEMBER: u32 = 365 * 86_400;

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route(LOGIN, post(login))
        .route("/api/status", get(status))
        .route("/api/app", get(app))
        .route("/api/filters", get(filters))
        .route("/api/anilist/login", post(log_in_to_anilist))
        .route("/api/anilist/logout", post(log_out_of_anilist))
        .route("/api/anilist/sync", post(sync))
        .route("/api/news", get(news).delete(clear_news))
        .route("/api/news/seen", post(see_news))
        .route("/api/news/said", get(said))
}

#[derive(Deserialize)]
struct Password {
    password: String,
}

/// Lets a device in that has the password.
async fn login(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Json(given): Json<Password>,
) -> Answer<Response> {
    let server = &backend.server;
    if let Some(wait) = server.tries.wait(caller.ip(), Instant::now()) {
        let minutes = wait.as_secs().div_ceil(60);
        let text = format!("Too many wrong passwords. Try again in {minutes} min.");
        return Err(Failure::new(StatusCode::TOO_MANY_REQUESTS, text));
    }
    if !is_same(&given.password, &backend.settings().server.password) {
        server.tries.failed(caller.ip(), Instant::now());
        tokio::time::sleep(WRONG_PASSWORD_WAIT).await;
        return Err(Failure::new(StatusCode::UNAUTHORIZED, "Wrong password."));
    }
    server.tries.passed(caller.ip());
    let session = work(backend, |b| {
        let failed = || Error::new("The password can't be kept.");
        Ok(b.server.session(b).ok_or_else(failed)?)
    })
    .await?;
    let cookie =
        format!("{COOKIE}={session}; Path=/; Max-Age={REMEMBER}; HttpOnly; SameSite=Strict");
    Ok(([(SET_COOKIE, cookie)], Json(())).into_response())
}

/// Asked for every few seconds: whether something is out of date, and what
/// goes on.
async fn status(State(backend): Of) -> Json<Value> {
    let scan = backend.scan_progress();
    let shows_torrents = backend.settings().torrent.show_active_count;
    Json(json!({
        "revision": backend.revision(),
        "scan": scan.map(|s| json!({"message": s.message, "done": s.done, "total": s.total})),
        "downloads": backend.downloads.active_count(),
        "manga": backend.manga_downloads.active_count(),
        "torrents": if shows_torrents { backend.torrents.active_count() } else { 0 },
        "unmatched": backend.files().unmatched.len(),
        "hasServer": backend.sharing.has_hub(),
        "canSync": !backend.sharing.company().is_empty(),
        "canUpload": !backend.sharing.takers().is_empty(),
        "mpv": backend.outside.now().map(|now| describe_now(&backend, &now)),
        "mpvTrouble": backend.outside.trouble(),
        "said": backend.notifications.said_after(0).last().map_or(0, |(number, _)| *number),
    }))
}

/// What plays in mpv, for a bar like the window's.
fn describe_now(backend: &Backend, now: &Now) -> Value {
    let request = &now.request;
    let language = backend.settings().ui.title_language;
    json!({
        "id": request.media.as_ref().map(|media| media.id),
        "title": request.media.as_ref().map(|media| media.title(language)),
        "episode": request.episode,
        "name": request.title,
        "position": now.position,
        "duration": now.duration,
        "isPaused": now.paused,
    })
}

async fn app(State(backend): Of, Extension(caller): Extension<Caller>) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let settings = b.settings();
        let ui = &settings.ui;
        let holiday = ui.holiday.now();
        let theme = holiday.dress(Theme::find(&ui.theme).with_accent(&ui.accent));
        let viewer = b.anilist.viewer();
        let waiting = viewer.as_ref().map_or(0, |_| b.anilist.queued_count());
        let news = notifications::all(b);
        let api = "https://anilist.co/api/v2/oauth/authorize";
        let client = &settings.anilist.client_id;
        Ok(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "isHere": caller.is_here(),
            "system": std::env::consts::OS,
            "viewer": viewer.map(|v| json!({
                "name": v.name,
                "avatar": v.avatar.large,
                "address": user_address(&v.name),
            })),
            "loginAddress": format!("{api}?client_id={client}&response_type=token"),
            "newShows": news.new_count(List::Shows),
            "newSystem": news.new_count(List::System),
            "isOffline": settings.offline,
            "waiting": waiting,
            "mutesNotices": ui.mute_notices,
            "theme": themes::colors(theme),
            "themeName": Theme::find(&ui.theme).name,
            "holiday": (holiday != Holiday::Off).then_some(holiday),
            "holidayMoves": ui.holiday_effects && !ui.reduced_motion,
            "blursUnwatched": ui.blur_unwatched,
            "cardSize": ui.card_size,
            "reducesMotion": ui.reduced_motion,
            "hasOnline": settings.online_stream.enabled,
            "hasManga": settings.manga.enabled,
            "hasFolders": !settings.library.folders.is_empty(),
            "hasLibrary": !settings.library.off,
            "folders": if caller.is_here() { &settings.library.folders[..] } else { &[] },
            "hasExtensions": !b.extensions.installed().is_empty(),
            "playback": settings.playback,
            "manga": {"mode": settings.manga.reading_mode, "direction": settings.manga.direction},
            "torrent": {"provider": settings.torrent.default_provider,
                "resolution": settings.torrent.preferred_resolution},
            "quality": settings.ani_cli.quality,
        }))
    })
    .await
}

/// What a search can be narrowed to.
async fn filters() -> Json<Value> {
    Json(json!({
        "genres": searches::GENRES,
        "formats": searches::FORMATS,
        "mangaFormats": searches::MANGA_FORMATS,
        "statuses": searches::STATUSES,
        "countries": searches::COUNTRIES,
        "sources": searches::SOURCES,
        "scores": searches::SCORES,
        "firstYear": searches::FIRST_YEAR,
        "popularTags": searches::POPULAR_TAGS.to_vec(),
    }))
}

// --- AniList ------------------------------------------------------------------

#[derive(Deserialize)]
struct Code {
    code: String,
}

async fn log_in_to_anilist(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Json(given): Json<Code>,
) -> Answer<Json<()>> {
    // Another device may log in, but not put another account in one's place.
    if backend.anilist.viewer().is_some() {
        only_here(caller)?;
    }
    json(backend, move |b| {
        b.log_in(&given.code)?;
        Ok(())
    })
    .await
}

async fn log_out_of_anilist(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
) -> Answer<Json<()>> {
    only_here(caller)?;
    json(backend, |b| {
        b.logout();
        Ok(())
    })
    .await
}

/// Sends what waits to be sent, and asks for the lists.
async fn sync(State(backend): Of) -> Answer<Json<()>> {
    json(backend, |b| b.sync()).await
}

// --- news -----------------------------------------------------------------------

fn describe(news: &News) -> Value {
    json!({
        "title": news.title,
        "text": news.text,
        "image": news.image,
        "at": news.at,
        "isBad": news.topic.is_bad(),
        "topic": news.topic,
        "media": news.media.map(|(kind, id)| json!({
            "id": id,
            "isManga": kind == MediaKind::Manga,
        })),
    })
}

async fn news(State(backend): Of) -> Answer<Json<Value>> {
    json(backend, |b| {
        let news = notifications::all(b);
        let all = |news: &[News]| news.iter().map(describe).collect::<Vec<_>>();
        Ok(json!({
            "shows": all(news.of(List::Shows)),
            "system": all(news.of(List::System)),
            "newShows": news.new_count(List::Shows),
            "newSystem": news.new_count(List::System),
        }))
    })
    .await
}

#[derive(Deserialize)]
struct After {
    after: i64,
}

/// What was said on the desktop since the page last asked, for the page to
/// say it too.
async fn said(State(backend): Of, Query(ask): Query<After>) -> Json<Vec<Value>> {
    let said = backend.notifications.said_after(ask.after);
    Json(said.iter().map(|(_, news)| describe(news)).collect())
}

#[derive(Deserialize)]
struct Seen {
    list: List,
}

async fn see_news(State(backend): Of, Json(seen): Json<Seen>) -> Answer<Json<()>> {
    json(backend, move |b| {
        // The latest comes first.
        if let Some(latest) = notifications::all(b).of(seen.list).first() {
            notifications::mark_seen(b, seen.list, latest.at);
        }
        Ok(())
    })
    .await
}

async fn clear_news(State(backend): Of) -> Answer<Json<()>> {
    json(backend, |b| {
        notifications::clear_system(b);
        Ok(())
    })
    .await
}
