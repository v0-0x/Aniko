//! What each episode is called and looks like, from ani.zip, or AniList
//! for those it doesn't name.

use std::collections::BTreeMap;
use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::anilist::{Media, MediaId};
use crate::db::Db;
use crate::util::text::{first_non_empty, regex};
use crate::util::{Error, Result, http};

const HOUR: Duration = Duration::from_secs(3600);
const WEEK: Duration = Duration::from_secs(7 * 24 * 3600);

/// How long not to ask again about an anime after that failed.
const RETRY_AFTER: Duration = Duration::from_secs(180);

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct EpisodeInfo {
    pub title: String,
    pub image: String,
    pub summary: String,
    pub air_date: String,
    /// Minutes.
    pub runtime: i32,
    /// Its id on AniDB, 0 when it isn't known.
    pub anidb_id: i64,
}

/// An anime's episodes, by number as ani.zip writes it ("1", "S1").
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Episodes {
    episodes: BTreeMap<String, EpisodeInfo>,
    episode_count: usize,
    /// The anime's id on AniDB, 0 when it isn't known.
    pub anidb_id: i64,
}

impl Episodes {
    pub fn get(&self, episode: i32) -> Option<&EpisodeInfo> {
        self.episodes.get(&episode.to_string())
    }

    /// How many regular episodes are known.
    pub fn count(&self) -> usize {
        self.episodes
            .keys()
            .filter(|k| k.parse::<i32>().is_ok())
            .count()
    }

    /// Those of AniList's streaming sites, which have names and pictures only.
    fn streamed(media: &Media) -> Self {
        static TITLE: LazyLock<Regex> = LazyLock::new(|| regex(r"^Episode (\d+)\s*[-:–]\s*(.+)$"));
        let episodes = media.streaming_episodes.iter().filter_map(|episode| {
            let parts = TITLE.captures(&episode.title)?;
            let number: i32 = parts[1].parse().ok()?;
            let info = EpisodeInfo {
                title: parts[2].trim().to_owned(),
                image: episode.thumbnail.clone(),
                ..EpisodeInfo::default()
            };
            Some((number.to_string(), info))
        });
        Self {
            episodes: episodes.collect(),
            ..Self::default()
        }
    }

    /// With the names and pictures it lacks from `other`.
    fn filled_from(mut self, other: Self) -> Self {
        for (number, theirs) in other.episodes {
            let ours = self.episodes.entry(number).or_default();
            if ours.title.is_empty() {
                ours.title = theirs.title;
            }
            if ours.image.is_empty() {
                ours.image = theirs.image;
            }
        }
        self
    }
}

fn cache_key(id: MediaId) -> String {
    format!("anizip:{id}")
}

fn named_key(id: MediaId) -> String {
    format!("anilist-episodes:{id}")
}

/// Keeps what AniList calls an anime's episodes.
pub fn keep_named(db: &Db, media: &Media) {
    let named = Episodes::streamed(media);
    if !named.episodes.is_empty() {
        db.cache(&named_key(media.id), &named, WEEK);
    }
}

fn with_named(db: &Db, id: MediaId, episodes: Episodes) -> Episodes {
    match db.cached_stale(&named_key(id)) {
        Some(named) => episodes.filled_from(named),
        None => episodes,
    }
}

/// What's known here, without asking ani.zip.
pub fn known(db: &Db, id: MediaId) -> Option<Episodes> {
    match db.cached_stale(&cache_key(id)) {
        Some(episodes) => Some(with_named(db, id, episodes)),
        None => db.cached_stale(&named_key(id)),
    }
}

/// Fetches an anime's episodes, unless what's known is recent.
pub fn fetch(db: &Db, id: MediaId) -> Result<Episodes> {
    let key = cache_key(id);
    if let Some(episodes) = db.cached(&key) {
        return Ok(with_named(db, id, episodes));
    }
    let missed = format!("anizip-miss:{id}");
    if db.cached::<bool>(&missed).is_some() {
        let error = || Error("ani.zip couldn't be reached a moment ago.".to_owned());
        return known(db, id).ok_or_else(error);
    }
    let raw = match http::get_json::<RawAnime>(&format!(
        "https://api.ani.zip/mappings?anilist_id={id}"
    )) {
        Ok(raw) => raw,
        Err(e) => {
            db.cache(&missed, &true, RETRY_AFTER);
            return known(db, id).ok_or(e);
        }
    };
    let episodes = Episodes::from(raw);
    // One that's still airing gets new episodes all the time.
    let complete = episodes.episode_count > 0 && episodes.count() >= episodes.episode_count;
    db.cache(&key, &episodes, if complete { WEEK } else { 6 * HOUR });
    Ok(with_named(db, id, episodes))
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct RawAnime {
    episodes: BTreeMap<String, RawEpisode>,
    episode_count: Option<usize>,
    mappings: RawMappings,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct RawMappings {
    anidb_id: Option<i64>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct RawEpisode {
    title: BTreeMap<String, Option<String>>,
    image: Option<String>,
    overview: Option<String>,
    summary: Option<String>,
    air_date: Option<String>,
    airdate: Option<String>,
    runtime: Value,
    length: Value,
    anidb_eid: Option<i64>,
}

impl From<RawAnime> for Episodes {
    fn from(raw: RawAnime) -> Self {
        Self {
            episodes: raw
                .episodes
                .into_iter()
                .map(|(number, episode)| (number, episode.into()))
                .collect(),
            episode_count: raw.episode_count.unwrap_or(0),
            anidb_id: raw.mappings.anidb_id.unwrap_or(0),
        }
    }
}

impl From<RawEpisode> for EpisodeInfo {
    fn from(raw: RawEpisode) -> Self {
        let title = |lang| raw.title.get(lang).and_then(Option::as_deref).unwrap_or("");
        let either = |a: &Option<String>, b: &Option<String>| {
            first_non_empty([a, b].map(|s| s.as_deref().unwrap_or(""))).to_owned()
        };
        let minutes = |v: &Value| v.as_i64().unwrap_or(0) as i32;
        Self {
            title: first_non_empty(["en", "x-jat", "ja"].map(title)).to_owned(),
            image: raw.image.clone().unwrap_or_default(),
            summary: either(&raw.overview, &raw.summary),
            air_date: either(&raw.air_date, &raw.airdate),
            runtime: minutes(&raw.runtime).max(minutes(&raw.length)),
            anidb_id: raw.anidb_eid.unwrap_or(0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ani_zip() {
        let raw: RawAnime = serde_json::from_value(serde_json::json!({
            "episodeCount": 2,
            "mappings": {"anidb_id": 17617, "mal_id": 52991},
            "episodes": {
                "1": {"title": {"en": null, "x-jat": "Tabi"}, "overview": "A trip.", "length": 24, "anidbEid": 271, "airdate": "2023-09-29"},
                "2": {"title": {"en": "Two"}, "image": "https://i/2.jpg", "runtime": null},
                "S1": {"title": {"en": "Special"}}
            }
        }))
        .unwrap();
        let episodes = Episodes::from(raw);
        assert_eq!(episodes.count(), 2);
        assert_eq!(episodes.anidb_id, 17617);
        assert_eq!(episodes.get(1).unwrap().anidb_id, 271);
        let first = episodes.get(1).unwrap();
        assert_eq!((first.title.as_str(), first.runtime), ("Tabi", 24));
        assert_eq!(
            (first.summary.as_str(), first.air_date.as_str()),
            ("A trip.", "2023-09-29")
        );
        assert_eq!(episodes.get(2).unwrap().image, "https://i/2.jpg");
        assert!(episodes.get(3).is_none());
    }

    #[test]
    fn takes_missing_names_from_anilist() {
        let db = Db::in_memory();
        let media: Media = serde_json::from_value(serde_json::json!({
            "id": 7,
            "streamingEpisodes": [
                {"title": "Episode 2 - Theirs", "thumbnail": "https://i/2.jpg"},
                {"title": "Episode 1 - The Journey's End", "thumbnail": null},
                {"title": "Trailer"}
            ]
        }))
        .unwrap();
        keep_named(&db, &media);
        let named = known(&db, 7).unwrap();
        assert_eq!(named.count(), 2);
        assert_eq!(named.get(1).unwrap().title, "The Journey's End");

        let two = EpisodeInfo {
            title: "Ours".to_owned(),
            ..EpisodeInfo::default()
        };
        let ours = Episodes {
            episodes: BTreeMap::from([("2".to_owned(), two)]),
            ..Episodes::default()
        };
        db.cache(&cache_key(7), &ours, WEEK);
        let second = known(&db, 7).unwrap().get(2).unwrap().clone();
        assert_eq!(
            (second.title.as_str(), second.image.as_str()),
            ("Ours", "https://i/2.jpg")
        );
    }
}
