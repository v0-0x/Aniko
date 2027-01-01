//! Using another computer's `ani-cli`, downloads and torrent client: what
//! goes back and forth about them, in Aniko's words.

use std::sync::Weak;
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use url::form_urlencoded;

use super::call::{Call, Target};
use super::peers::Peer;
use super::{Sharing, lock};
use crate::anicli::{AniCli, Elsewhere, Found, Stream};
use crate::anilist::MediaId;
use crate::backend::Backend;
use crate::downloads::Download;
use crate::online::ANI_CLI;
use crate::settings::StreamMode;
use crate::torrents::client::{ClientError, State, Torrent, TorrentClient};
use crate::util::{Error, Result};

/// `ani-cli` takes its time.
const PATIENCE: Duration = Duration::from_secs(3 * 60);

/// How long a computer with `ani-cli` is waited for, when none answered yet.
const WAIT: Duration = Duration::from_secs(8);

// --- ani-cli ------------------------------------------------------------------

/// What another one asks of `ani-cli` here.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AniCliWish {
    pub query: String,
    pub mode: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub index: usize,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub episode: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub quality: String,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

impl AniCliWish {
    pub fn mode(&self) -> StreamMode {
        if self.mode == StreamMode::Dub.as_str() {
            StreamMode::Dub
        } else {
            StreamMode::Sub
        }
    }
}

/// What it has for that.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AniCliAnswer {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub results: Option<Vec<Found>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub episodes: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream: Option<Stream>,
    /// It ran, but it didn't work.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error: String,
}

/// The `ani-cli` of whoever has one and shares with this computer.
pub struct OthersAniCli(pub Weak<Backend>);

impl OthersAniCli {
    fn ask(&self, what: &str, wish: &AniCliWish) -> Result<AniCliAnswer> {
        let missing = || {
            Error::new(
                "ani-cli isn't installed. Install it, or set its path in Settings › Streaming \
                 & torrents.",
            )
        };
        let b = self.0.upgrade().ok_or_else(missing)?;
        let host = b.sharing.wait_for_ani_cli(&b).ok_or_else(missing)?;
        let path = format!("/api/peer/anicli/{what}");
        let call = Call::post(&path, wish).within(PATIENCE);
        let answer: AniCliAnswer = call.json(&b, &host)?;
        if answer.error.is_empty() {
            Ok(answer)
        } else {
            Err(Error(answer.error))
        }
    }
}

impl Elsewhere for OthersAniCli {
    fn search(&self, query: &str, mode: StreamMode) -> Result<Vec<Found>> {
        let wish = AniCliWish {
            query: query.to_owned(),
            mode: mode.as_str().to_owned(),
            ..AniCliWish::default()
        };
        Ok(self.ask("search", &wish)?.results.unwrap_or_default())
    }

    fn episodes(&self, query: &str, index: usize, mode: StreamMode) -> Result<Vec<String>> {
        let wish = AniCliWish {
            query: query.to_owned(),
            mode: mode.as_str().to_owned(),
            index,
            ..AniCliWish::default()
        };
        Ok(self.ask("episodes", &wish)?.episodes.unwrap_or_default())
    }

    fn resolve(
        &self,
        query: &str,
        index: usize,
        episode: &str,
        mode: StreamMode,
        quality: &str,
    ) -> Result<Stream> {
        let wish = AniCliWish {
            query: query.to_owned(),
            mode: mode.as_str().to_owned(),
            index,
            episode: episode.to_owned(),
            quality: quality.to_owned(),
        };
        let stream = self.ask("resolve", &wish)?.stream;
        let stream =
            stream.filter(|s| s.url.starts_with("https://") || s.url.starts_with("http://"));
        stream.ok_or_else(|| Error::new("ani-cli found no stream of that episode."))
    }
}

impl Sharing {
    /// One with `ani-cli` that's on: the one downloads go to first, then who
    /// was heard from last.
    fn ani_cli_host(&self, b: &Backend) -> Option<Target> {
        let now = Instant::now();
        let first = b.settings().sharing.download_to.clone();
        let peers = lock(&self.peers);
        let fitting = |peer: &&Peer| {
            peer.known.shares && peer.has_ani_cli && peer.has_address() && peer.is_online(now)
        };
        let best = peers
            .iter()
            .filter(fitting)
            .max_by_key(|peer| (peer.id == first, peer.known.seen))?;
        Target::of(best).ok()
    }

    /// The same, after asking around if there's none.
    fn wait_for_ani_cli(&self, b: &Backend) -> Option<Target> {
        let has_hosts = || self.is_on() && lock(&self.peers).iter().any(|p| p.known.shares);
        if let Some(host) = self.ani_cli_host(b) {
            return Some(host);
        }
        if !has_hosts() {
            return None;
        }
        self.refresh();
        let started = Instant::now();
        while started.elapsed() < WAIT {
            std::thread::sleep(Duration::from_millis(250));
            if let Some(host) = self.ani_cli_host(b) {
                return Some(host);
            }
        }
        None
    }

    /// Whose `ani-cli` is used when there's none here.
    pub fn ani_cli_from(&self, b: &Backend) -> Option<String> {
        self.ani_cli_host(b).map(|host| host.name)
    }

    /// Whether there's none here, and nobody's to use.
    pub fn lacks_ani_cli(&self, b: &Backend) -> bool {
        !AniCli::is_installed(&b.settings().ani_cli) && self.ani_cli_host(b).is_none()
    }
}

// --- downloads ------------------------------------------------------------------

/// Episodes to download, as they're watched online.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct EpisodesWish {
    pub provider: String,
    pub media_id: MediaId,
    /// Aniko has them as numbers with a point.
    pub episodes: Vec<f64>,
    pub dub: bool,
    pub quality: String,
}

/// Torrents to download.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TorrentsWish {
    pub media_id: MediaId,
    pub uris: Vec<String>,
}

/// A download, in Aniko's words.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Item {
    id: String,
    media_id: MediaId,
    episode: i32,
    anime_title: String,
    image: String,
    mode: String,
    /// `anicli` or `stream`.
    source: String,
    provider: String,
    status: String,
    progress: f32,
    speed: String,
    eta: String,
    done: String,
    error: String,
    /// The file it was saved as, there.
    output: String,
    quality: String,
    created_at: i64,
    updated_at: i64,
}

impl From<Download> for Item {
    fn from(d: Download) -> Self {
        let is_ani_cli = d.provider == ANI_CLI;
        Self {
            id: d.id,
            media_id: d.media_id,
            episode: d.episode,
            anime_title: d.title,
            image: d.image,
            mode: d.mode.as_str().to_owned(),
            source: if is_ani_cli { "anicli" } else { "stream" }.to_owned(),
            provider: d.provider,
            status: word(&d.status),
            progress: d.progress,
            speed: d.speed,
            eta: d.left,
            done: d.so_far,
            error: d.error,
            output: d.path.to_string_lossy().into_owned(),
            quality: d.quality,
            created_at: d.created_at,
            updated_at: d.created_at,
        }
    }
}

impl From<Item> for Download {
    fn from(item: Item) -> Self {
        Self {
            id: item.id,
            media_id: item.media_id,
            episode: item.episode,
            title: item.anime_title,
            image: item.image,
            mode: if item.mode == StreamMode::Dub.as_str() {
                StreamMode::Dub
            } else {
                StreamMode::Sub
            },
            provider: item.provider,
            quality: item.quality,
            status: from_word(&item.status),
            progress: item.progress,
            speed: item.speed,
            left: item.eta,
            so_far: item.done,
            error: item.error,
            path: item.output.into(),
            created_at: item.created_at,
            ..Self::default()
        }
    }
}

/// The word JSON has for something, and back: the usual one for a word that
/// isn't known.
pub(super) fn word(what: &impl Serialize) -> String {
    let value = serde_json::to_value(what).unwrap_or_default();
    value.as_str().unwrap_or_default().to_owned()
}

pub(super) fn from_word<T: DeserializeOwned + Default>(word: &str) -> T {
    serde_json::from_value(word.into()).unwrap_or_default()
}

impl Sharing {
    /// The computer that downloads go to, or `None` when they stay here. An
    /// error when it doesn't take them now.
    pub fn download_host(&self, b: &Backend) -> Result<Option<Target>> {
        let id = &b.settings().sharing.download_to;
        if id.is_empty() {
            return Ok(None);
        }
        let peers = lock(&self.peers);
        let peer = peers.get(id);
        match peer.filter(|p| p.known.shares && p.known.takes_downloads && self.is_on()) {
            Some(peer) => Target::of(peer).map(Some),
            None => Err(Error(format!(
                "{} doesn't take your downloads any more. Settings › Devices & network says where they go.",
                peer.map_or("That computer", Peer::name)
            ))),
        }
    }

    /// The same one's name, whether it takes them or not.
    pub fn download_host_name(&self, b: &Backend) -> Option<String> {
        let id = &b.settings().sharing.download_to;
        let peers = lock(&self.peers);
        let name = || peers.get(id).map_or("That computer", Peer::name).to_owned();
        (!id.is_empty()).then(name)
    }

    /// Has a host download episodes.
    pub fn send_episodes(&self, b: &Backend, host: &Target, wish: &EpisodesWish) -> Result<()> {
        Call::post("/api/peer/downloads/stream", wish).ask(b, host)?;
        Ok(())
    }

    /// The downloads on a host.
    pub fn downloads_on(&self, b: &Backend, host: &Target) -> Result<Vec<Download>> {
        let items: Option<Vec<Item>> = Call::get("/api/peer/downloads/list").json(b, host)?;
        Ok(items
            .unwrap_or_default()
            .into_iter()
            .map(Item::into)
            .filter(|d: &Download| b.anilist.is_allowed(d.media_id))
            .collect())
    }

    /// Cancels a download on a host, or starts it again.
    pub fn change_download(
        &self,
        b: &Backend,
        host: &Target,
        id: &str,
        is_retried: bool,
    ) -> Result<()> {
        let id: String = form_urlencoded::byte_serialize(id.as_bytes()).collect();
        let what = if is_retried { "retry" } else { "cancel" };
        let path = format!("/api/peer/downloads/{id}/{what}");
        Call::post(&path, &serde_json::json!({})).ask(b, host)?;
        Ok(())
    }

    /// Starts a host's torrent client.
    pub fn start_client_on(&self, b: &Backend, host: &Target) -> Result<()> {
        let call = Call::post("/api/peer/torrents/start", &serde_json::json!({}));
        call.within(PATIENCE).ask(b, host)?;
        Ok(())
    }

    /// Has a host's torrent client download these.
    pub fn send_torrents(&self, b: &Backend, host: &Target, wish: &TorrentsWish) -> Result<()> {
        Call::post("/api/peer/downloads/torrent", wish).ask(b, host)?;
        Ok(())
    }
}

// --- the torrent client -----------------------------------------------------------

/// A torrent, in Aniko's words.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TorrentItem {
    hash: String,
    name: String,
    size: i64,
    progress: f32,
    down_speed: i64,
    up_speed: i64,
    /// -1 when it isn't known.
    eta: i64,
    state: String,
    seeds: i64,
    peers: i64,
    save_path: String,
    content_path: String,
    added_on: i64,
    ratio: f64,
}

impl From<Torrent> for TorrentItem {
    fn from(t: Torrent) -> Self {
        Self {
            hash: t.hash,
            name: t.name,
            size: t.size,
            progress: t.progress,
            down_speed: t.down_speed,
            up_speed: t.up_speed,
            eta: t.seconds_left.unwrap_or(-1),
            state: word(&t.state),
            seeds: t.seeds,
            peers: t.peers,
            save_path: String::new(),
            content_path: t.path,
            added_on: 0,
            ratio: t.ratio,
        }
    }
}

impl From<TorrentItem> for Torrent {
    fn from(item: TorrentItem) -> Self {
        Self {
            hash: item.hash,
            name: item.name,
            size: item.size,
            progress: item.progress,
            down_speed: item.down_speed,
            up_speed: item.up_speed,
            seconds_left: Some(item.eta).filter(|s| *s >= 0),
            state: from_word::<State>(&item.state),
            seeds: item.seeds,
            peers: item.peers,
            path: item.content_path,
            ratio: item.ratio,
        }
    }
}

/// How a torrent client is.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ClientStatus {
    pub client: String,
    pub connected: bool,
    pub version: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error: String,
    /// It's running, but doesn't take the login.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub needs_auth: bool,
}

/// What to do with some torrents.
#[derive(Debug, Serialize, Deserialize)]
pub struct TorrentAction {
    pub hashes: Vec<String>,
    pub action: String,
}

/// The torrent client of the computer that downloads go to.
pub struct OthersClient(pub Weak<Backend>);

impl OthersClient {
    fn call(&self, call: &Call<'_>) -> Result<super::call::Answer, ClientError> {
        let b = self.0.upgrade();
        let b = b.ok_or_else(|| Error::new("Aniko is closing."))?;
        let host = b.sharing.download_host(&b)?;
        let host = host.ok_or_else(|| Error::new("Downloads stay on this computer."))?;
        Ok(call.ask(&b, &host)?)
    }

    fn act(&self, hash: &str, action: &str) -> Result<(), ClientError> {
        let action = TorrentAction {
            hashes: vec![hash.to_owned()],
            action: action.to_owned(),
        };
        self.call(&Call::post("/api/peer/torrents/action", &action))?;
        Ok(())
    }
}

impl From<Error> for ClientError {
    fn from(e: Error) -> Self {
        Self::Other(e.0)
    }
}

impl TorrentClient for OthersClient {
    fn version(&self) -> Result<String, ClientError> {
        let answer = self.call(&Call::get("/api/peer/torrents/status"))?;
        let status: ClientStatus = answer.json()?;
        if status.connected {
            Ok(status.version)
        } else if status.needs_auth {
            Err(ClientError::Refused(status.error))
        } else {
            Err(ClientError::Unreachable(status.error))
        }
    }

    fn list(&self) -> Result<Vec<Torrent>, ClientError> {
        let answer = self.call(&Call::get("/api/peer/torrents/list"))?;
        let list: Option<Vec<TorrentItem>> = answer.json()?;
        Ok(list
            .unwrap_or_default()
            .into_iter()
            .map(TorrentItem::into)
            .collect())
    }

    /// Where they're saved is for that computer to say.
    fn add(&self, links: &[String], _folder: &str) -> Result<(), ClientError> {
        let wish = TorrentsWish {
            media_id: 0,
            uris: links.to_vec(),
        };
        self.call(&Call::post("/api/peer/downloads/torrent", &wish))?;
        Ok(())
    }

    fn pause(&self, hash: &str) -> Result<(), ClientError> {
        self.act(hash, "pause")
    }

    fn resume(&self, hash: &str) -> Result<(), ClientError> {
        self.act(hash, "resume")
    }

    fn remove(&self, hash: &str, with_files: bool) -> Result<(), ClientError> {
        self.act(hash, if with_files { "removeData" } else { "remove" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::downloads::Status;

    #[test]
    fn speaks_of_downloads_like_aniko() {
        let item: Item = serde_json::from_str(
            r#"{"id":"1a","mediaId":5,"episode":2,"animeTitle":"Show","mode":"dub",
                "source":"anicli","provider":"ani-cli","status":"canceled","progress":0.5,
                "speed":"1 MB/s","eta":"2m","output":"/anime/Show/2.mp4","createdAt":7}"#,
        )
        .unwrap();
        let download = Download::from(item);
        assert_eq!(
            (download.title.as_str(), download.left.as_str()),
            ("Show", "2m")
        );
        assert_eq!(
            (download.status, download.mode),
            (Status::Canceled, StreamMode::Dub)
        );
        let told = serde_json::to_value(Item::from(download)).unwrap();
        assert_eq!(told["source"], "anicli");
        assert_eq!(told["status"], "canceled");
        assert_eq!(told["output"], "/anime/Show/2.mp4");
    }

    #[test]
    fn speaks_of_torrents_like_aniko() {
        let item: TorrentItem =
            serde_json::from_str(r#"{"hash":"ab","eta":-1,"state":"seeding","contentPath":"/a"}"#)
                .unwrap();
        let torrent = Torrent::from(item);
        assert_eq!(
            (torrent.seconds_left, torrent.state),
            (None, State::Seeding)
        );
        assert_eq!(TorrentItem::from(torrent).state, "seeding");
        assert_eq!(from_word::<State>("something new"), State::Queued);
    }
}
