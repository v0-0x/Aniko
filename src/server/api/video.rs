//! Playing: a video's file, what's made of it, and how far it was watched.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::backend::Backend;
use crate::player::outside;
use crate::player::tracks::Track;
use crate::player::{TrackKind, delay_key, prepare};
use crate::server::body::{Local, kind_of, send, send_converted, send_file};
use crate::server::guard::Caller;
use crate::server::login::random_key;
use crate::server::proxy;
use crate::server::reply::{Answer, Failure, json, only_here, work};
use crate::server::transcode::{self, How, Start};
use crate::server::videos::{From, Late, Progress, Reading, Video, Wanted};
use crate::settings::Screen;
use crate::share::{Awake, RemoteFile, Sending};
use crate::util::{Error, Result};

type Of = State<Arc<Backend>>;

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/api/play", post(play))
        .route("/api/watched", post(watched_late))
        .route("/api/mpv", post(control_mpv))
        .route("/api/video/{key}/file", get(file))
        .route("/api/video/{key}/web/{name}", get(web))
        .route("/api/video/{key}/start", get(start))
        .route("/api/video/{key}/stream", get(stream))
        .route("/api/video/{key}/parts", post(open_parts))
        .route(
            "/api/video/{key}/parts/{id}",
            get(first_part).delete(close_parts),
        )
        .route("/api/video/{key}/parts/{id}/{name}", get(part))
        .route("/api/video/{key}/subtitles/{track}", get(subtitles))
        .route("/api/video/{key}/fonts", get(fonts))
        .route("/api/video/{key}/fonts/{name}", get(font))
        .route("/api/video/{key}/thumb", get(thumb))
        .route("/api/video/{key}/skips", get(skips))
        .route("/api/video/{key}/progress", post(progress))
        .route("/api/video/{key}/track", post(choose_track))
        .route("/api/video/{key}/tracks", post(found_tracks))
        .route("/api/video/{key}/delay", post(set_delay))
        .route("/api/video/{key}/source", post(choose_source))
        .route("/api/video/{key}/mpv", post(go_outside))
        .route("/api/video/{key}/torrent", get(torrent))
}

/// Players come back after a restart of Sabiko, or a day: they ask to play
/// it again then.
fn find(backend: &Backend, key: &str) -> Answer<Arc<Video>> {
    let gone = || Failure::new(StatusCode::GONE, "This video isn't open any more.");
    backend.server.video(key).ok_or_else(gone)
}

/// What players say they can play that are mpv themselves: everything.
const NATIVE: &str = "native";

#[derive(Deserialize)]
struct Play {
    play: Wanted,
    #[serde(default)]
    caps: String,
    /// Instead of where it was left.
    start: Option<f64>,
    /// Instead of the player in the settings.
    screen: Option<Screen>,
}

/// Opens a video for the page, or in an mpv of its own on this computer.
async fn play(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Json(ask): Json<Play>,
) -> Answer<Json<Value>> {
    if ask.screen == Some(Screen::Mpv) {
        only_here(caller)?;
    }
    json(backend, move |b| {
        let play = ask.play.into_play(b)?;
        let mut request = prepare(b, &play)?;
        request.start = ask.start.map_or(request.start, |start| start.max(0.0));
        if caller.is_here() {
            let usual = || request.plays_outside(&b.settings().playback);
            if ask
                .screen
                .map_or_else(usual, |screen| screen == Screen::Mpv)
            {
                outside::play(b, request);
                return Ok(json!({"isOutside": true}));
            }
        }
        let video = b.server.open_video(b, request, ask.caps == NATIVE)?;
        Ok(video.describe(b, &ask.caps))
    })
    .await
}

/// What a player watched while Sabiko was away, or had forgotten its video.
async fn watched_late(State(backend): Of, Json(late): Json<Late>) -> Answer<Json<()>> {
    json(backend, move |b| late.keep(b)).await
}

#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
enum Control {
    Toggle,
    Seek { by: f64 },
    Stop,
}

/// The buttons for the mpv that plays on this computer.
async fn control_mpv(State(backend): Of, Json(control): Json<Control>) -> Json<()> {
    match control {
        Control::Toggle => backend.outside.toggle_pause(),
        Control::Seek { by } => backend.outside.seek_by(by),
        Control::Stop => backend.outside.stop(),
    }
    Json(())
}

#[derive(Deserialize)]
struct Other {
    /// Which of the video's sources.
    source: usize,
    at: f64,
    #[serde(default)]
    caps: String,
}

/// Goes on from another of the places it can be watched from.
async fn choose_source(
    State(backend): Of,
    Path(key): Path<String>,
    Json(ask): Json<Other>,
) -> Answer<Json<Value>> {
    let video = find(&backend, &key)?;
    json(backend, move |b| {
        let source = video.request.sources.get(ask.source);
        let source = source.ok_or_else(|| Error::new("It has no such source."))?;
        let request = video.request.at(source.clone(), ask.at.max(0.0));
        let video = b.server.open_video(b, request, ask.caps == NATIVE)?;
        Ok(video.describe(b, &ask.caps))
    })
    .await
}

#[derive(Deserialize)]
struct Outside {
    at: f64,
}

/// Goes on in an mpv of its own on this computer.
async fn go_outside(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Path(key): Path<String>,
    Json(ask): Json<Outside>,
) -> Answer<Json<()>> {
    only_here(caller)?;
    let request = &find(&backend, &key)?.request;
    let request = request.at(request.stream.clone(), ask.at.max(0.0));
    outside::play(&backend, request);
    Ok(Json(()))
}

/// Keeps this computer awake while another plays from it.
fn awake(backend: &Arc<Backend>, caller: Caller) -> Option<Sending> {
    (!caller.is_here()).then(|| Awake::hold(backend))
}

async fn file(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Path(key): Path<String>,
    headers: HeaderMap,
) -> Answer<Response> {
    let video = find(&backend, &key)?;
    work(backend, move |b| {
        let kept = (awake(b, caller), Reading::of(&video));
        match video.from {
            From::Web(_) => {
                let target = proxy::parse(video.path())?;
                web_part(&video, &target, &headers)
            }
            From::Shared => {
                let source = Box::new(RemoteFile::open(&video.request.stream)?);
                Ok(send(&headers, kind_of(video.path()), source, kept))
            }
            From::Torrent => {
                let reader = b.torrents.streamer.reader(video.path());
                let gone =
                    || Failure::new(StatusCode::GONE, "This torrent was stopped. Play it again.");
                let source = Box::new(reader.ok_or_else(gone)?);
                Ok(send(&headers, kind_of(video.path()), source, kept))
            }
            From::File => send_file(video.path().as_ref(), &headers, kept).map_err(|e| {
                let missing = "The file isn't there. Was it moved, or is its drive not connected?";
                match e.kind() {
                    std::io::ErrorKind::NotFound => Failure::missing(missing),
                    _ => e.into(),
                }
            }),
        }
    })
    .await
}

fn web_part(video: &Video, target: &url::Url, headers: &HeaderMap) -> Answer<Response> {
    let address = format!("/api/video/{}/web/", video.key);
    proxy::pass_on(&video.request.stream, target, headers, &address)
}

async fn web(
    State(backend): Of,
    Path((key, name)): Path<(String, String)>,
    headers: HeaderMap,
) -> Answer<Response> {
    let video = find(&backend, &key)?;
    let target = proxy::address_of(&name).filter(|_| matches!(video.from, From::Web(_)));
    let target = target.ok_or_else(|| Failure::missing("That isn't part of the video."))?;
    work(backend, move |_| web_part(&video, &target, &headers)).await
}

/// A time in a video, and how it's to be sent from there.
struct At {
    at: f64,
    how: How,
}

/// Where a converted video starts when it's asked for from `at`: the player
/// has to know, as copied video only starts at some places.
async fn start(
    State(backend): Of,
    Path(key): Path<String>,
    Query(ask): Query<Vec<(String, String)>>,
) -> Answer<Json<Value>> {
    let (video, ask) = (find(&backend, &key)?, read(&ask)?);
    json(backend, move |b| {
        let plan = video.plan(b, &ask.how, false)?;
        let (start, plan) = video.start(b, plan, ask.at);
        Ok(json!({
            "start": start,
            "method": plan.method(),
            // To be asked for again: only so it starts there.
            "full": !plan.copies_video(),
            "duration": video.probe(b)?.duration,
        }))
    })
    .await
}

fn read(query: &[(String, String)]) -> Answer<At> {
    let get = |name: &str| query.iter().find(|(n, _)| n == name).map(|(_, v)| &**v);
    let number = |name| get(name).and_then(|v| v.parse::<usize>().ok());
    let method = match get("method") {
        Some("remux") => Some(transcode::Method::Remux),
        Some("transcode") => Some(transcode::Method::Transcode),
        _ => None,
    };
    let at = get("at").map_or(Ok(0.0), str::parse::<f64>);
    let at = at.ok().filter(|at| at.is_finite());
    let odd = || Failure::new(StatusCode::BAD_REQUEST, "That isn't a time.");
    Ok(At {
        at: at.ok_or_else(odd)?,
        how: How {
            caps: get("caps").unwrap_or("").to_owned(),
            audio: number("audio").unwrap_or(0),
            burn: number("burn"),
            software: get("software") == Some("1"),
            full: get("full") == Some("1"),
            method,
        },
    })
}

/// The video as ffmpeg makes it, from where [`start`] said.
async fn stream(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Path(key): Path<String>,
    Query(ask): Query<Vec<(String, String)>>,
) -> Answer<Response> {
    let (video, ask) = (find(&backend, &key)?, read(&ask)?);
    let kept = awake(&backend, caller);
    let begin = move |left: &_| {
        let settings = &backend.settings().transcode;
        let plan = video.plan(&backend, &ask.how, false)?;
        let (probe, input) = (video.probe(&backend)?, video.input(&backend));
        transcode::convert(settings, plan, probe, &input, ask.at, left)
    };
    Ok(send_converted(begin, kept).await?)
}

#[derive(Deserialize)]
struct Parts {
    #[serde(default)]
    at: f64,
    #[serde(default)]
    client: String,
    #[serde(flatten)]
    how: How,
}

/// The same in parts, for players that need it so.
async fn open_parts(
    State(backend): Of,
    Path(key): Path<String>,
    Json(ask): Json<Parts>,
) -> Answer<Json<Value>> {
    let video = find(&backend, &key)?;
    json(backend, move |b| {
        // Reading from before the start may stall, and nobody would notice.
        let plan = video.plan(b, &ask.how, true)?.without_preroll();
        let (start, plan) = video.start(b, plan, ask.at.max(0.0));
        let session = b.server.hls.open(
            random_key()?,
            Start {
                settings: b.settings().transcode.clone(),
                plan,
                probe: video.probe(b)?.clone(),
                input: video.input(b),
                start,
                client: ask.client,
            },
        )?;
        Ok(json!({
            "id": session.id,
            "start": session.start,
            "method": session.method,
            "full": session.is_full,
            "duration": video.probe(b)?.duration,
            "address": format!("/api/video/{}/parts/{}/index.m3u8", video.key, session.id),
        }))
    })
    .await
}

/// Where in the parts what's still there starts: of a long video the first
/// ones go.
async fn first_part(
    State(backend): Of,
    Path((_, id)): Path<(String, String)>,
) -> Answer<Json<f64>> {
    json(backend, move |b| {
        let ended = || Error::new("This video has ended.");
        b.server.hls.starts_at(&id).ok_or_else(ended)
    })
    .await
}

async fn close_parts(State(backend): Of, Path((_, id)): Path<(String, String)>) {
    backend.server.hls.stop(&id);
}

async fn part(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Path((key, id, name)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Answer<Response> {
    let ended = || Failure::new(StatusCode::GONE, "This video has ended.");
    work(backend, move |b| {
        if name == "index.m3u8" {
            let address = format!("/api/video/{key}/parts/{id}/");
            let list = b.server.hls.list(&id, &address).ok_or_else(ended)?;
            let kind = [(CONTENT_TYPE, "application/vnd.apple.mpegurl")];
            return Ok((kind, list).into_response());
        }
        let file = b.server.hls.part(&id, &name).ok_or_else(ended)?;
        let source = Box::new(Local::new(file)?);
        Ok(send(&headers, "video/mp4", source, awake(b, caller)))
    })
    .await
}

#[derive(Deserialize)]
struct Lines {
    #[serde(default)]
    styled: u8,
    /// Where the player is, in seconds.
    #[serde(default)]
    at: f64,
}

/// Where subtitles start, when not at the video's start, and whether there
/// are more to come.
const LINES_FROM: &str = "x-sabiko-from";
const HAS_MORE: &str = "x-sabiko-more";

async fn subtitles(
    State(backend): Of,
    Path((key, track)): Path<(String, usize)>,
    Query(ask): Query<Lines>,
) -> Answer<Response> {
    let video = find(&backend, &key)?;
    work(backend, move |b| {
        let is_styled = ask.styled == 1;
        let at = if ask.at.is_finite() { ask.at } else { 0.0 };
        let part = video.subtitles(b, track, is_styled, at)?;
        let kind = if is_styled { "text/plain" } else { "text/vtt" };
        let headers = [
            (CONTENT_TYPE.as_str(), format!("{kind}; charset=utf-8")),
            (LINES_FROM, part.from.to_string()),
            (HAS_MORE, u8::from(part.has_more).to_string()),
        ];
        Ok((headers, part.text).into_response())
    })
    .await
}

/// The names of the fonts in a video, for its subtitles.
async fn fonts(State(backend): Of, Path(key): Path<String>) -> Answer<Json<Vec<String>>> {
    let video = find(&backend, &key)?;
    json(backend, move |b| Ok(video.fonts(b)?.names.clone())).await
}

async fn font(State(backend): Of, Path((key, name)): Path<(String, String)>) -> Answer<Response> {
    let video = find(&backend, &key)?;
    let is_name = name.strip_suffix(".font");
    let is_name = is_name.is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()));
    if !is_name {
        return Err(Failure::missing("There's no such font."));
    }
    work(backend, move |b| {
        let font = std::fs::read(video.fonts(b)?.dir.path().join(name))?;
        let headers = [
            (CONTENT_TYPE, "application/octet-stream"),
            (CACHE_CONTROL, "private, max-age=86400"),
        ];
        Ok((headers, font).into_response())
    })
    .await
}

/// A picture of what's at a time, for the seek bar.
async fn thumb(
    State(backend): Of,
    Path(key): Path<String>,
    Query(ask): Query<Vec<(String, String)>>,
) -> Answer<Response> {
    let (video, at) = (find(&backend, &key)?, read(&ask)?.at);
    if video.from != From::File {
        // It'd be fetched from all over.
        return Err(Failure::missing("There are no pictures of this."));
    }
    work(backend, move |b| {
        let settings = &b.settings().transcode;
        let picture = b.server.thumbs.get(settings, video.path(), at)?;
        let headers = [
            (CONTENT_TYPE, "image/jpeg"),
            (CACHE_CONTROL, "private, max-age=86400"),
        ];
        Ok((headers, picture.to_vec()).into_response())
    })
    .await
}

#[derive(Deserialize)]
struct Length {
    length: f64,
}

async fn skips(
    State(backend): Of,
    Path(key): Path<String>,
    Query(ask): Query<Length>,
) -> Answer<Json<Value>> {
    let video = find(&backend, &key)?;
    json(backend, move |b| {
        let settings = &b.settings().playback;
        let skips = video.skips(b, ask.length).into_iter().map(|skip| {
            json!({
                "kind": skip.kind,
                "start": skip.start,
                "end": skip.end,
                "isAutomatic": skip.kind.is_automatic(settings),
            })
        });
        Ok(skips.collect())
    })
    .await
}

async fn progress(
    State(backend): Of,
    Path(key): Path<String>,
    Json(progress): Json<Progress>,
) -> Answer<Json<()>> {
    let video = find(&backend, &key)?;
    json(backend, move |b| video.progressed(b, &progress)).await
}

#[derive(Deserialize)]
struct Chosen {
    kind: TrackKind,
    id: Option<i64>,
}

async fn choose_track(
    State(backend): Of,
    Path(key): Path<String>,
    Json(chosen): Json<Chosen>,
) -> Answer<Json<()>> {
    let video = find(&backend, &key)?;
    json(backend, move |b| video.remember(b, chosen.kind, chosen.id)).await
}

/// The tracks mpv found, for a player that is one. Answers which to play.
async fn found_tracks(
    State(backend): Of,
    Path(key): Path<String>,
    Json(found): Json<Vec<Track>>,
) -> Answer<Json<Value>> {
    let video = find(&backend, &key)?;
    json(backend, move |b| Ok(video.found(b, found))).await
}

#[derive(Deserialize)]
struct Delay {
    seconds: f64,
}

async fn set_delay(
    State(backend): Of,
    Path(key): Path<String>,
    Json(delay): Json<Delay>,
) -> Answer<Json<()>> {
    let video = find(&backend, &key)?;
    json(backend, move |b| -> Result<()> {
        match &video.request.media {
            Some(media) => {
                let seconds = delay.seconds.clamp(-600.0, 600.0);
                b.db.set_kv(&delay_key(media.id), &seconds)
            }
            None => Ok(()),
        }
    })
    .await
}

/// How the torrent that's played is doing.
async fn torrent(State(backend): Of, Path(key): Path<String>) -> Answer<Json<Value>> {
    find(&backend, &key)?;
    json(backend, |b| -> Result<Value> {
        let own = b.torrents.streamer.status();
        let status = own.or_else(|| b.sharing.torrent_there(b));
        Ok(status.map_or(
            Value::Null,
            |s| json!({"progress": s.progress, "speed": s.speed, "peers": s.peers}),
        ))
    })
    .await
}
