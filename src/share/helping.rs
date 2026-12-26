//! What this computer does for the others: its `ani-cli` finds episodes for
//! them, and those that may download here use its torrent client and its
//! library's folders.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use std::time::Instant;

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use regex::Regex;
use serde_json::{Value, json};

use super::caller::{Allowed, Answer, Caller, Downloader, Refused, work};
use super::lock;
use super::reception::{Folders, NotTaken, PIECE, Stand, stand};
use super::remote::{
    AniCliAnswer, AniCliWish, ClientStatus, EpisodesWish, Item, TorrentAction, TorrentItem,
    TorrentsWish, word,
};
use super::routes::read;
use super::upload::MANGA;
use crate::anicli::AniCli;
use crate::anilist::MediaId;
use crate::backend::{Backend, NoticeKind};
use crate::online::Via;
use crate::settings::StreamMode;
use crate::torrents::client::ClientError;
use crate::util::format::count;
use crate::util::text::regex;
use crate::{downloads, manga, torrents};

/// Larger than any of these requests are.
const MAX_WISH: usize = 1 << 20;

/// A season at once, not the whole of One Piece by mistake.
const MAX_EPISODES: usize = 200;
const MAX_TORRENTS: usize = 50;

static HASH: LazyLock<Regex> = LazyLock::new(|| regex("^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$"));

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/anicli/{what}", post(ani_cli))
        .route("/torrents/status", get(client_status))
        .route("/torrents/list", get(torrent_list))
        .route("/torrents/action", post(torrent_action))
        .route("/torrents/start", post(start_client))
        .route("/downloads/list", get(download_list))
        .route("/downloads/stream", post(download_episodes))
        .route("/downloads/torrent", post(download_torrents))
        .route("/downloads/{id}/{what}", post(change_download))
        .route("/upload", get(upload).post(upload))
        .route("/note", post(note))
}

fn nothing() -> Answer<Json<Value>> {
    Ok(Json(Value::Null))
}

// --- ani-cli ---------------------------------------------------------------------

async fn ani_cli(
    State(b): State<Arc<Backend>>,
    Allowed(_): Allowed,
    Path(what): Path<String>,
    body: Bytes,
) -> Answer<Json<AniCliAnswer>> {
    work(b, move |b| {
        let wish: AniCliWish = read(&body, MAX_WISH)?;
        let mut settings = b.settings().ani_cli.clone();
        // Not another's again: that may ask here.
        if !AniCli::is_installed(&settings) {
            return Err(Refused::bad("ani-cli isn't installed there"));
        }
        if !wish.quality.is_empty() {
            settings.quality.clone_from(&wish.quality);
        }
        let mode = wish.mode();
        let mut answer = AniCliAnswer::default();
        let found = match what.as_str() {
            "search" => b
                .anicli
                .search(&settings, &wish.query, mode)
                .map(|found| answer.results = Some(found)),
            "episodes" => b
                .anicli
                .episodes(&settings, &wish.query, wish.index, mode)
                .map(|episodes| answer.episodes = Some(episodes)),
            "resolve" => b
                .anicli
                .resolve(&settings, &wish.query, wish.index, &wish.episode, mode)
                .map(|stream| answer.stream = Some(stream)),
            _ => return Err(Refused::missing("ani-cli can't do that")),
        };
        // It worked as far as this computer goes.
        if let Err(e) = found {
            answer.error = e.0;
        }
        Ok(Json(answer))
    })
    .await
}

// --- the torrent client --------------------------------------------------------------

async fn client_status(
    State(b): State<Arc<Backend>>,
    Downloader(_): Downloader,
) -> Answer<Json<ClientStatus>> {
    work(b, |b| {
        let settings = b.settings();
        let mut status = ClientStatus {
            client: word(&settings.torrent.default_client),
            ..ClientStatus::default()
        };
        match b.torrents.own_client(&settings) {
            Err(e) => status.error = e.0,
            Ok(client) => match client.version() {
                Ok(version) => (status.connected, status.version) = (true, version),
                Err(e) => {
                    status.needs_auth = matches!(e, ClientError::Refused(_));
                    status.error = e.to_string();
                }
            },
        }
        Ok(Json(status))
    })
    .await
}

async fn torrent_list(
    State(b): State<Arc<Backend>>,
    Downloader(_): Downloader,
) -> Answer<Json<Vec<TorrentItem>>> {
    work(b, |b| {
        let client = b.torrents.own_client(&b.settings())?;
        let list = client.list().map_err(crate::util::Error::from)?;
        Ok(Json(list.into_iter().map(TorrentItem::from).collect()))
    })
    .await
}

async fn torrent_action(
    State(b): State<Arc<Backend>>,
    Downloader(_): Downloader,
    body: Bytes,
) -> Answer<Json<Value>> {
    work(b, move |b| {
        let wish: TorrentAction = read(&body, MAX_WISH)?;
        // To a client, none in particular is every one.
        if wish.hashes.is_empty() {
            return Err(Refused::bad("no torrent given"));
        }
        if let Some(odd) = wish.hashes.iter().find(|hash| !HASH.is_match(hash)) {
            return Err(Refused::bad(format!("not a torrent: {odd}")));
        }
        let client = b.torrents.own_client(&b.settings())?;
        for hash in &wish.hashes {
            let done = match wish.action.as_str() {
                "pause" => client.pause(hash),
                "resume" => client.resume(hash),
                "remove" => client.remove(hash, false),
                "removeData" => client.remove(hash, true),
                _ => return Err(Refused::bad("torrents can't do that")),
            };
            done.map_err(crate::util::Error::from)?;
        }
        nothing()
    })
    .await
}

async fn start_client(
    State(b): State<Arc<Backend>>,
    Downloader(_): Downloader,
) -> Answer<Json<Value>> {
    work(b, |b| {
        torrents::start_own_client(b)?;
        nothing()
    })
    .await
}

// --- downloads ---------------------------------------------------------------------------

async fn download_list(
    State(b): State<Arc<Backend>>,
    Downloader(_): Downloader,
) -> Json<Vec<Item>> {
    Json(b.downloads.all().into_iter().map(Item::from).collect())
}

/// Refuses an anime that who asks may not watch.
fn check_anime(b: &Backend, caller: &Caller, id: MediaId) -> Answer<()> {
    if caller.rules.is_some() && id <= 0 {
        let why = "parental controls are on: say what anime it's of";
        return Err(Refused::forbidden(why));
    }
    caller.check(b, id)
}

async fn download_episodes(
    State(b): State<Arc<Backend>>,
    Downloader(caller): Downloader,
    body: Bytes,
) -> Answer<Json<Value>> {
    work(b, move |b| {
        let wish: EpisodesWish = read(&body, MAX_WISH)?;
        check_anime(b, &caller, wish.media_id)?;
        if wish.episodes.len() > MAX_EPISODES {
            let why = format!("at most {MAX_EPISODES} episodes at once");
            return Err(Refused::bad(why));
        }
        let is_whole = |n: &&f64| n.fract() == 0.0 && (1.0..100_000.0).contains(*n);
        let episodes = wish.episodes.iter().filter(is_whole);
        let episodes: Vec<i32> = episodes.map(|n| *n as i32).collect();
        if episodes.is_empty() {
            return Err(Refused::bad("no episode given"));
        }
        let via = Via {
            provider: wish.provider,
            mode: if wish.dub {
                StreamMode::Dub
            } else {
                StreamMode::Sub
            },
        };
        let media = b.media(wish.media_id)?;
        let quality = match wish.quality.as_str() {
            "" => b.settings().ani_cli.quality.clone(),
            quality => quality.to_owned(),
        };
        downloads::queue_here(b, &media, &via, &episodes, &quality)?;
        let what = count(episodes.len(), "episode");
        let text = format!("{} is downloading {what} to this computer", caller.name);
        b.notify(NoticeKind::Success, text);
        Ok(Json(json!({ "queued": episodes.len() })))
    })
    .await
}

/// A magnet link, or the address of a .torrent file.
fn is_torrent_link(link: &str) -> bool {
    let is_file = |url: url::Url| {
        matches!(url.scheme(), "http" | "https") && url.path().ends_with(".torrent")
    };
    link.starts_with("magnet:?") || url::Url::parse(link).is_ok_and(is_file)
}

async fn download_torrents(
    State(b): State<Arc<Backend>>,
    Downloader(caller): Downloader,
    body: Bytes,
) -> Answer<Json<Value>> {
    work(b, move |b| {
        let wish: TorrentsWish = read(&body, MAX_WISH)?;
        check_anime(b, &caller, wish.media_id)?;
        if wish.uris.is_empty() || wish.uris.len() > MAX_TORRENTS {
            let why = format!("between 1 and {MAX_TORRENTS} torrents at once");
            return Err(Refused::bad(why));
        }
        if !wish.uris.iter().all(|link| is_torrent_link(link)) {
            return Err(Refused::bad("not a magnet link or a .torrent address"));
        }
        let folder = torrents::add_here(b, wish.media_id, &wish.uris)?;
        let what = count(wish.uris.len(), "torrent");
        let text = format!("{} sent {what} to the torrent client here", caller.name);
        b.notify(NoticeKind::Success, text);
        Ok(Json(json!({ "savePath": folder })))
    })
    .await
}

async fn change_download(
    State(b): State<Arc<Backend>>,
    Downloader(_): Downloader,
    Path((id, what)): Path<(String, String)>,
) -> Answer<Json<Value>> {
    match what.as_str() {
        "cancel" => b.downloads.cancel(&id),
        "retry" => b.downloads.retry(&id),
        _ => return Err(Refused::missing("downloads can't do that")),
    }
    nothing()
}

// --- files from others --------------------------------------------------------------------

impl IntoResponse for NotTaken {
    fn into_response(self) -> Response {
        let body = json!({ "error": self.why, "have": self.have });
        (self.status, Json(body)).into_response()
    }
}

/// The folder a file goes to, and whether it's the manga's.
fn folder_of(b: &Backend, wanted: &str) -> Result<(PathBuf, bool), NotTaken> {
    let settings = b.settings();
    if wanted == MANGA {
        let dir = manga::library(&settings.manga).dir;
        std::fs::create_dir_all(&dir)?;
        return Ok((dir, true));
    }
    let folders = &settings.library.folders;
    let missing = || NotTaken {
        status: StatusCode::NOT_FOUND,
        why: if folders.is_empty() {
            "there's no library folder there to put files in".to_owned()
        } else {
            "there's no such library folder".to_owned()
        },
        have: 0,
    };
    let index = if wanted.is_empty() {
        Some(0)
    } else {
        wanted.parse::<usize>().ok()
    };
    let folder = index.and_then(|index| folders.get(index));
    Ok((folder.ok_or_else(missing)?.clone(), false))
}

/// The folders there are, how far a file is, or a piece of one.
async fn upload(
    State(b): State<Arc<Backend>>,
    Downloader(caller): Downloader,
    method: Method,
    Query(query): Query<HashMap<String, String>>,
    body: Bytes,
) -> Response {
    let Some(path) = query.get("path").filter(|path| !path.is_empty()).cloned() else {
        let folders = &b.settings().library.folders;
        return Json(Folders {
            folders: folders.iter().map(|f| f.display().to_string()).collect(),
            chunk: PIECE,
            manga: true,
        })
        .into_response();
    };
    let taken = work(b, move |b| {
        let number = |name: &str| query.get(name).and_then(|n| n.parse::<u64>().ok());
        let is_piece = method == Method::POST;
        let (Some(total), Some(at)) = (
            number("total"),
            number("offset").or((!is_piece).then_some(0)),
        ) else {
            return Err(Refused::bad(
                "the file's size and the piece's place are needed",
            ));
        };
        let wanted = query.get("folder").map_or("", String::as_str);
        let take = || -> Result<Stand, NotTaken> {
            let (folder, is_manga) = folder_of(b, wanted)?;
            if !is_piece {
                return stand(&folder, &path, total);
            }
            let stand = b.sharing.reception.take(&folder, &path, at, total, &body)?;
            if stand.done {
                crate::log!("sharing: {} came from {}", stand.path, caller.name);
                if is_manga {
                    b.changed();
                } else {
                    b.scan(false);
                }
            }
            Ok(stand)
        };
        Ok(take())
    })
    .await;
    match taken {
        Ok(Ok(stand)) => Json(stand).into_response(),
        Ok(Err(why)) => why.into_response(),
        Err(why) => why.into_response(),
    }
}

/// What went wrong with a player that plays from here, for the log.
async fn note(
    State(b): State<Arc<Backend>>,
    Allowed(caller): Allowed,
    body: Bytes,
) -> Answer<Json<Value>> {
    const LONGEST: usize = 300;
    #[derive(serde::Deserialize)]
    struct Note {
        text: String,
    }
    let note: Note = read(&body, MAX_WISH)?;
    let text = note.text.replace(char::is_control, " ");
    let text: String = text.trim().chars().take(LONGEST).collect();
    let is_calm = {
        let mut noted = lock(&b.sharing.noted);
        let last = noted.replace(Instant::now());
        last.is_none_or(|at| at.elapsed().as_secs() >= 2)
    };
    if !text.is_empty() && is_calm {
        crate::log!("sharing: the player on {}: {text}", caller.name);
    }
    nothing()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_torrents_from_other_links() {
        assert!(is_torrent_link("magnet:?xt=urn:btih:abc"));
        assert!(is_torrent_link("https://nyaa.si/download/1.torrent"));
        for odd in [
            "file:///etc/a.torrent",
            "https://nyaa.si/",
            "/a.torrent",
            "",
        ] {
            assert!(!is_torrent_link(odd), "{odd}");
        }
        assert!(HASH.is_match(&"a1".repeat(20)) && HASH.is_match(&"A1".repeat(32)));
        assert!(!HASH.is_match("all") && !HASH.is_match(&"a1".repeat(21)));
    }
}
