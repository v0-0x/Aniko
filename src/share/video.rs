//! What other computers play from here: files of the library as they are, and
//! what's made of them for who can't play them so, like Aniko's TV app and
//! browsers.

use std::collections::HashMap;
use std::path::{Path as FilePath, PathBuf};
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{FromRequestParts, Path, Query, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, RequestPartsExt, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::awake::Awake;
use super::caller::{Allowed, Answer, Caller, Downloader, Refused, is_shared, work};
use super::playing::TORRENT;
use super::routes::read;
use super::streaming::Streamed;
use crate::backend::Backend;
use crate::server::body::{Local, kind_of, send, send_converted, send_file};
use crate::server::random_key;
use crate::server::transcode::{self, How, Input, Method, Probe, Start, Stream};
use crate::torrents::search::magnet_from_hash;
use crate::util::Result;

/// Larger than any of these requests are.
const MAX_WISH: usize = 64 << 10;

/// Where Aniko's players find a video in parts. An Aniko that gets a list of
/// them puts its own address in the place of this.
fn parts_address(id: &str) -> String {
    format!("/api/local/hls/{id}/")
}

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/local/file", get(file))
        .route("/local/probe", get(probe))
        .route("/local/transcode", get(converted))
        .route("/local/seekpoint", get(seek_point))
        .route("/local/subtitle", get(subtitle))
        .route("/local/thumb", get(thumb))
        .route("/local/hls", post(open_parts))
        .route("/local/hls/{id}", delete(close_parts))
        .route("/local/hls/{id}/{name}", get(part))
        .route("/torrents/stream", post(open_torrent))
        .route("/torrentstream/{id}", get(torrent))
        .route("/torrentstream/{id}/stop", post(stop_torrent))
}

/// A video that who asks for it may have. Nothing else on this computer is
/// ever given out by its path.
enum Video {
    File(PathBuf),
    Torrent(Arc<Streamed>),
}

impl Video {
    fn find(b: &Backend, caller: &Caller, path: &str) -> Answer<Self> {
        if let Some(id) = path.strip_prefix(TORRENT) {
            return Ok(Self::Torrent(find_torrent(b, caller, id)?));
        }
        let file = b.files();
        let file = file.find(FilePath::new(path)).filter(|f| is_shared(f));
        let file = file.ok_or_else(|| Refused::missing("that file isn't shared"))?;
        caller.check(b, file.media_id)?;
        Ok(Self::File(file.path.clone()))
    }

    fn input(&self) -> Input {
        match self {
            Self::File(path) => Input::file(path.to_string_lossy()),
            Self::Torrent(torrent) => torrent.input(),
        }
    }

    fn probe(&self, b: &Backend) -> Result<Probe> {
        let settings = &b.settings().transcode;
        match self {
            Self::File(path) => transcode::probe_file(&b.db, settings, &path.to_string_lossy()),
            Self::Torrent(torrent) => torrent.probe(settings),
        }
    }

    /// Only files have others next to them.
    fn file(&self) -> Answer<&FilePath> {
        match self {
            Self::File(path) => Ok(path),
            Self::Torrent(_) => Err(Refused::missing("there's none of a torrent")),
        }
    }
}

/// What's asked for in a request's address, besides the video.
struct Wish(HashMap<String, String>);

impl Wish {
    fn text(&self, name: &str) -> &str {
        self.0.get(name).map_or("", String::as_str)
    }

    /// A time; the start, when it isn't one.
    fn time(&self, name: &str) -> f64 {
        let time = self.text(name).parse().unwrap_or(0.0);
        if f64::is_finite(time) {
            time.max(0.0)
        } else {
            0.0
        }
    }

    fn number(&self, name: &str) -> Option<usize> {
        self.text(name).parse().ok()
    }

    fn how(&self) -> How {
        How {
            caps: self.text("caps").to_owned(),
            audio: self.number("audio").unwrap_or(0),
            method: method(self.text("method")),
            burn: self.number("sub"),
            software: self.text("encoder") == "software",
            full: false,
        }
    }
}

fn method(name: &str) -> Option<Method> {
    match name {
        "remux" => Some(Method::Remux),
        "transcode" => Some(Method::Transcode),
        _ => None,
    }
}

/// A request for something of a video, whose path is in its address.
struct Asked {
    video: Video,
    wish: Wish,
}

impl FromRequestParts<Arc<Backend>> for Asked {
    type Rejection = Refused;

    async fn from_request_parts(parts: &mut Parts, b: &Arc<Backend>) -> Answer<Self> {
        let Allowed(caller) = parts.extract().await?;
        let wish = parts.extract::<Query<HashMap<_, _>>>().await;
        let Query(wish) = wish.map_err(|e| Refused::bad(e.body_text()))?;
        work(Arc::clone(b), move |b| {
            let wish = Wish(wish);
            let video = Video::find(b, &caller, wish.text("path"))?;
            Ok(Self { video, wish })
        })
        .await
    }
}

fn unreadable(e: &std::io::Error) -> Refused {
    match e.kind() {
        std::io::ErrorKind::NotFound => Refused::missing("that file isn't there any more"),
        _ => Refused(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn file(
    State(b): State<Arc<Backend>>,
    Asked { video, .. }: Asked,
    headers: HeaderMap,
) -> Answer<Response> {
    work(b, move |b| {
        let kept = Awake::hold(b);
        match &video {
            Video::File(path) => send_file(path, &headers, kept).map_err(|e| unreadable(&e)),
            Video::Torrent(torrent) => {
                let (source, reading) = torrent.read().ok_or_else(gone)?;
                let kind = kind_of(&torrent.name);
                Ok(send(&headers, kind, Box::new(source), (kept, reading)))
            }
        }
    })
    .await
}

/// What a player has to know of a video.
async fn probe(State(b): State<Arc<Backend>>, Asked { video, wish }: Asked) -> Answer<Json<Value>> {
    work(b, move |b| {
        let nearby = video.file().map(transcode::external_subtitles);
        let nearby = nearby.unwrap_or_default().into_iter();
        let nearby: Vec<_> = nearby
            .map(|s| json!({ "name": s.name, "path": s.path, "language": s.lang }))
            .collect();
        // Sabiko plays anything: it need not wait for the rest.
        if wish.text("brief") == "1" {
            let size = video.file()?.metadata().map_err(|e| unreadable(&e))?.len();
            return Ok(Json(json!({ "size": size, "externalSubs": nearby })));
        }
        let probe = video.probe(b)?;
        let mode = b.settings().transcode.mode;
        let (method, reason) = transcode::decide(&probe, mode, 0, &transcode::Caps::parse(""));
        let (video, audio) = (probe.video.len(), probe.audio.len());
        Ok(Json(json!({
            "path": wish.text("path"),
            "container": probe.container,
            "duration": probe.duration,
            "size": probe.size,
            "video": tracks(&probe.video, "video", 0),
            "audio": tracks(&probe.audio, "audio", video),
            "subtitles": tracks(&probe.subtitles, "subtitle", video + audio),
            "externalSubs": nearby,
            "method": method,
            "reason": reason,
        })))
    })
    .await
}

/// Tracks of a kind in Aniko's words. `before` is how many of the other kinds
/// there are: files mostly have them in this order.
fn tracks(all: &[Stream], kind: &str, before: usize) -> Vec<Value> {
    let track = |(place, s): (usize, &Stream)| {
        json!({
            "index": before + place,
            "typeIndex": place,
            "type": kind,
            "codec": s.codec,
            "language": s.lang,
            "title": s.title,
            "default": s.is_default,
            "forced": s.is_forced,
            "channels": s.channels,
            "width": s.width,
            "height": s.height,
            "profile": s.profile,
            "pixFmt": s.pixels,
            "bitmap": s.is_picture(),
        })
    };
    all.iter().enumerate().map(track).collect()
}

/// The video as ffmpeg makes it, from where [`seek_point`] said.
async fn converted(
    State(b): State<Arc<Backend>>,
    Asked { video, wish }: Asked,
) -> Answer<Response> {
    let kept = Awake::hold(&b);
    let begin = move |left: &_| {
        let settings = &b.settings().transcode;
        let probe = video.probe(&b)?;
        let start = wish.time("start");
        let how = How {
            full: b.server.unsure.has(wish.text("path"), start),
            ..wish.how()
        };
        let plan = how.plan(settings, &probe, false)?;
        transcode::convert(settings, plan, &probe, &video.input(), start, left)
    };
    Ok(send_converted(begin, kept).await?)
}

/// Where the video really starts when it's asked for from a time.
async fn seek_point(
    State(b): State<Arc<Backend>>,
    Asked { video, wish }: Asked,
) -> Answer<Json<Value>> {
    work(b, move |b| {
        let settings = &b.settings().transcode;
        let (probe, how) = (video.probe(b)?, wish.how());
        let plan = how.plan(settings, &probe, wish.text("hls") == "1")?;
        let could_copy = plan.copies_video();
        let input = video.input();
        let (start, plan) = transcode::start(settings, plan, &input, probe.clock, wish.time("t"));
        let is_unsure = could_copy && !plan.copies_video();
        if is_unsure {
            b.server.unsure.add(wish.text("path"), start);
        }
        // Said only when it's another than the player's.
        let is_changed = how.burn.is_some() || is_unsure;
        Ok(Json(
            if is_changed && how.method != Some(Method::Transcode) {
                json!({ "start": start, "method": Method::Transcode })
            } else {
                json!({ "start": start })
            },
        ))
    })
    .await
}

/// A video's subtitles, its own or a file next to it: as WebVTT, but for
/// Sabiko, which takes the file as it is.
async fn subtitle(State(b): State<Arc<Backend>>, Asked { video, wish }: Asked) -> Answer<Response> {
    work(b, move |b| {
        let nearby = wish.text("external");
        let text = if nearby.is_empty() {
            let index = wish.number("index").unwrap_or(0);
            let track = transcode::Track::new(video.input(), index, false);
            (b.server.embedded).whole(&b.settings().transcode, track)?
        } else {
            let path = video.file()?;
            let found = transcode::external_subtitles(path).into_iter();
            let found = found.into_iter().find(|s| s.path == FilePath::new(nearby));
            let found = found.ok_or_else(|| Refused::missing("those subtitles aren't there"))?;
            if wish.text("raw") == "1" {
                let sent = send_file(&found.path, &HeaderMap::new(), ());
                return sent.map_err(|e| unreadable(&e));
            }
            transcode::to_vtt(&transcode::external_file(path, &found.name)?)
        };
        Ok(([(CONTENT_TYPE, "text/vtt; charset=utf-8")], text).into_response())
    })
    .await
}

/// A picture of what's at a time, for the seek bar.
async fn thumb(State(b): State<Arc<Backend>>, Asked { video, wish }: Asked) -> Answer<Response> {
    work(b, move |b| {
        let path = video.file()?.to_string_lossy();
        let settings = &b.settings().transcode;
        let picture = b.server.thumbs.get(settings, &path, wish.time("t"))?;
        let headers = [
            (CONTENT_TYPE, "image/jpeg"),
            (CACHE_CONTROL, "private, max-age=86400"),
        ];
        Ok((headers, picture.to_vec()).into_response())
    })
    .await
}

// --- in parts -----------------------------------------------------------------------

#[derive(Default, Deserialize)]
#[serde(default)]
struct PartsWish {
    path: String,
    start: f64,
    audio: usize,
    method: String,
    caps: Vec<String>,
    sub: Option<usize>,
    client: String,
}

/// Whether a video in parts was started for this one: its id says for whom.
fn is_of(id: &str, caller: &Caller) -> bool {
    id.split_once('-')
        .is_some_and(|(_, whose)| whose == caller.id)
}

async fn open_parts(
    State(b): State<Arc<Backend>>,
    Allowed(caller): Allowed,
    body: Bytes,
) -> Answer<Json<Value>> {
    work(b, move |b| {
        let wish: PartsWish = read(&body, MAX_WISH)?;
        let video = Video::find(b, &caller, &wish.path)?;
        let how = How {
            caps: wish.caps.join(","),
            audio: wish.audio,
            method: method(&wish.method),
            burn: wish.sub,
            software: false,
            full: false,
        };
        let (settings, input) = (b.settings().transcode.clone(), video.input());
        let probe = video.probe(b)?;
        // Reading from before the start may stall, and nobody would notice.
        let plan = how.plan(&settings, &probe, true)?.without_preroll();
        let at = wish.start.max(0.0);
        let (start, plan) = transcode::start(&settings, plan, &input, probe.clock, at);
        let start = Start {
            settings,
            plan,
            probe,
            input,
            start,
            // Another device's player may have the same name.
            client: format!("{}/{}", caller.id, wish.client),
        };
        let id = format!("{}-{}", random_key()?, caller.id);
        let session = b.server.hls.open(id, start)?;
        Ok(Json(json!({
            "id": session.id,
            "url": format!("{}index.m3u8", parts_address(&session.id)),
            "start": session.start,
            "method": session.method,
        })))
    })
    .await
}

async fn close_parts(
    State(b): State<Arc<Backend>>,
    Allowed(caller): Allowed,
    Path(id): Path<String>,
) -> Json<Value> {
    if is_of(&id, &caller) {
        b.server.hls.stop(&id);
    }
    Json(Value::Null)
}

async fn part(
    State(b): State<Arc<Backend>>,
    Allowed(caller): Allowed,
    Path((id, name)): Path<(String, String)>,
    headers: HeaderMap,
) -> Answer<Response> {
    let ended = || Refused::missing("this stream has ended");
    if !is_of(&id, &caller) {
        return Err(ended());
    }
    work(b, move |b| {
        b.sharing.streaming.touch(&caller.id);
        let kept = Awake::hold(b);
        if name == "index.m3u8" {
            let list = b.server.hls.list(&id, &parts_address(&id));
            let headers = [
                (CONTENT_TYPE, "application/vnd.apple.mpegurl"),
                (CACHE_CONTROL, "no-store"),
            ];
            return Ok((headers, list.ok_or_else(ended)?).into_response());
        }
        let part = b.server.hls.part(&id, &name).ok_or_else(ended)?;
        let part = Local::new(part).map_err(|e| unreadable(&e))?;
        Ok(send(&headers, "video/mp4", Box::new(part), kept))
    })
    .await
}

// --- torrents -------------------------------------------------------------------------

fn gone() -> Refused {
    Refused::missing("this torrent isn't being played any more: play it again")
}

/// Whether one that may download here may play torrents too: nobody knows
/// what they hold.
fn check_torrents(b: &Backend, caller: &Caller) -> Answer<()> {
    if caller.rules.is_some() || b.sharing.controls().is_some() {
        let why = "parental controls are on: torrents can't be played";
        return Err(Refused::forbidden(why));
    }
    Ok(())
}

fn find_torrent(b: &Backend, caller: &Caller, id: &str) -> Answer<Arc<Streamed>> {
    check_torrents(b, caller)?;
    let torrent = b.sharing.streaming.get(id, &caller.id);
    torrent.filter(|_| caller.may_download).ok_or_else(gone)
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct TorrentWish {
    episode: i32,
    magnet: String,
    info_hash: String,
    name: String,
}

impl TorrentWish {
    fn magnet(&self) -> Answer<String> {
        if self.magnet.starts_with("magnet:?") {
            return Ok(self.magnet.clone());
        }
        let hash = self.info_hash.trim();
        let is_hash = match hash.len() {
            40 => hash.bytes().all(|b| b.is_ascii_hexdigit()),
            32 => hash
                .bytes()
                .all(|b| matches!(b, b'a'..=b'z' | b'A'..=b'Z' | b'2'..=b'7')),
            _ => false,
        };
        if !self.magnet.is_empty() || !is_hash {
            return Err(Refused::bad("that isn't a magnet link"));
        }
        Ok(magnet_from_hash(hash, &self.name))
    }
}

/// How it's doing, in Aniko's words.
fn describe(torrent: &Streamed) -> Value {
    let status = torrent.status();
    json!({
        "id": torrent.id,
        "name": torrent.name,
        "size": torrent.size,
        "done": (torrent.size as f64 * f64::from(status.progress)) as u64,
        "peers": status.peers,
        "seeds": 0,
        "speed": status.speed,
    })
}

async fn open_torrent(
    State(b): State<Arc<Backend>>,
    Downloader(caller): Downloader,
    body: Bytes,
) -> Answer<Json<Value>> {
    work(b, move |b| {
        check_torrents(b, &caller)?;
        let wish: TorrentWish = read(&body, MAX_WISH)?;
        let opened = b
            .sharing
            .streaming
            .open(&caller.id, &wish.magnet()?, wish.episode);
        let torrent = opened.map_err(|e| Refused(StatusCode::BAD_GATEWAY, e.0))?;
        Ok(Json(json!({
            "path": format!("{TORRENT}{}", torrent.id),
            "torrent": describe(&torrent),
        })))
    })
    .await
}

async fn torrent(
    State(b): State<Arc<Backend>>,
    Downloader(caller): Downloader,
    Path(id): Path<String>,
) -> Answer<Json<Value>> {
    work(b, move |b| {
        Ok(Json(describe(&*find_torrent(b, &caller, &id)?)))
    })
    .await
}

async fn stop_torrent(
    State(b): State<Arc<Backend>>,
    Downloader(caller): Downloader,
    Path(id): Path<String>,
) -> Answer<Json<Value>> {
    work(b, move |b| {
        if b.sharing.streaming.get(&id, &caller.id).is_some() {
            b.sharing.streaming.stop();
        }
        Ok(Json(Value::Null))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_players_wish() {
        let wish = [
            ("t", "nan"),
            ("start", "12.5"),
            ("sub", "-1"),
            ("audio", "1"),
        ];
        let wish = wish.map(|(name, value)| (name.to_owned(), value.to_owned()));
        let wish = Wish(wish.into());
        let times = ["t", "start", "none"].map(|name| wish.time(name));
        assert_eq!(times, [0.0, 12.5, 0.0]);
        let how = wish.how();
        assert_eq!((how.audio, how.burn, how.method), (1, None, None));
    }

    #[test]
    fn makes_magnet_links() {
        let link = |magnet: &str, hash: &str| {
            let wish = TorrentWish {
                magnet: magnet.into(),
                info_hash: hash.into(),
                ..TorrentWish::default()
            };
            wish.magnet().ok()
        };
        let hash = "0123456789abcdef0123456789ABCDEF01234567";
        let made = link("", hash).unwrap();
        assert!(made.starts_with(&format!("magnet:?xt=urn:btih:{hash}&")));
        assert!(link("magnet:?xt=urn:btih:abc", "").is_some());
        for (magnet, hash) in [("", "abc"), ("http://a/b.torrent", hash), ("", &hash[1..])] {
            assert_eq!(link(magnet, hash), None);
        }
    }
}
