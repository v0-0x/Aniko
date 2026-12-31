//! What sources of torrents, streams and manga have in common, whether
//! they're built in or extensions. The shapes are those marketplace
//! extensions use.

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::DateTime;
use serde::{Deserialize, Serialize};

use crate::anilist::Media;
use crate::util::Result;

pub type Headers = BTreeMap<String, String>;

// --- torrents ---------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TorrentResult {
    /// The id of the provider that found it.
    pub provider: String,
    pub name: String,
    /// Its page, or the .torrent file.
    pub link: String,
    pub download_url: String,
    pub magnet_link: String,
    pub info_hash: String,
    pub size: i64,
    pub seeders: i32,
    pub leechers: i32,
    pub download_count: i32,
    /// RFC 3339, or how feeds write it.
    pub date: String,
    /// Like `1080p`.
    pub resolution: String,
    pub release_group: String,
    pub episode_number: Option<i32>,
    pub is_batch: bool,
    pub is_best_release: bool,
    /// The provider is sure it's this anime.
    pub confirmed: bool,
    pub trusted: bool,
    pub remake: bool,
    pub dub: bool,
}

impl TorrentResult {
    /// When it came out, in seconds since 1970.
    pub fn published(&self) -> Option<i64> {
        DateTime::parse_from_rfc3339(&self.date)
            .or_else(|_| DateTime::parse_from_rfc2822(&self.date))
            .ok()
            .map(|date| date.timestamp())
    }

    /// Whether it can be downloaded from peers without its .torrent file.
    pub fn has_magnet(&self) -> bool {
        !self.magnet_link.is_empty() || !self.info_hash.is_empty()
    }
}

/// What to look for: an episode of an anime, or all of it.
#[derive(Debug, Clone, Default)]
pub struct TorrentQuery {
    pub media: Option<Arc<Media>>,
    /// Searched for instead of what's made up from the anime, if not empty.
    pub text: String,
    /// 0 for none in particular.
    pub episode: i32,
    pub batch: bool,
    /// A height such as `1080`; empty for any.
    pub resolution: String,
    pub anidb_anime: i64,
    pub anidb_episode: i64,
}

pub trait TorrentProvider: Send + Sync {
    fn id(&self) -> &str;
    fn name(&self) -> &str;
    fn search(&self, text: &str) -> Result<Vec<TorrentResult>>;
    fn smart_search(&self, query: &TorrentQuery) -> Result<Vec<TorrentResult>>;
    /// The magnet link of a result; some only have it on the torrent's page.
    fn magnet(&self, result: &TorrentResult) -> Result<String>;
}

// --- watching online ----------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OnlineAnime {
    pub id: String,
    pub title: String,
    pub url: String,
    pub sub_or_dub: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OnlineEpisode {
    pub id: String,
    pub number: f64,
    pub url: String,
    pub title: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OnlineSubtitle {
    pub id: String,
    pub url: String,
    pub language: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OnlineSource {
    pub url: String,
    /// `m3u8`, `mp4`…
    #[serde(rename = "type")]
    pub kind: String,
    pub quality: String,
    pub label: String,
    pub subtitles: Vec<OnlineSubtitle>,
}

/// Where an episode can be played from.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OnlineServer {
    pub server: String,
    pub headers: Headers,
    pub video_sources: Vec<OnlineSource>,
}

pub trait OnlineProvider: Send + Sync {
    fn id(&self) -> &str;
    fn name(&self) -> &str;
    fn supports_dub(&self) -> bool;
    /// Its servers' names; never empty.
    fn servers(&self) -> Vec<String>;
    fn search(&self, media: &Media, text: &str, dub: bool) -> Result<Vec<OnlineAnime>>;
    fn episodes(&self, media: &Media, anime: &str) -> Result<Vec<OnlineEpisode>>;
    fn server(&self, episode: &OnlineEpisode, server: &str) -> Result<OnlineServer>;
}

// --- manga ----------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FoundManga {
    pub id: String,
    pub title: String,
    pub synonyms: Vec<String>,
    pub year: i32,
    pub image: String,
    pub image_headers: Headers,
    pub search_rating: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Chapter {
    pub id: String,
    pub url: String,
    pub title: String,
    /// Its number, which may be `10.5`.
    pub chapter: String,
    pub index: f64,
    pub scanlator: String,
    pub language: String,
    pub rating: f64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ChapterPage {
    pub url: String,
    pub index: f64,
    /// To ask for the picture with.
    pub headers: Headers,
}

pub trait MangaProvider: Send + Sync {
    fn id(&self) -> &str;
    fn name(&self) -> &str;
    /// `year` is 0 when it isn't known.
    fn search(&self, text: &str, year: i32) -> Result<Vec<FoundManga>>;
    fn chapters(&self, manga: &str) -> Result<Vec<Chapter>>;
    fn pages(&self, chapter: &str) -> Result<Vec<ChapterPage>>;
}
