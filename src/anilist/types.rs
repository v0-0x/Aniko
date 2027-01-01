//! AniList's data, named as in its GraphQL schema.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::Arc;

use chrono::{NaiveDate, NaiveTime};
use serde::{Deserialize, Deserializer, Serialize};

use crate::settings::TitleLanguage;

pub type MediaId = i64;

/// AniList sends `null` for anything it doesn't know: read as the default.
pub(super) fn or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}

/// AniList has both, and lists of each.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MediaKind {
    #[default]
    Anime,
    Manga,
}

impl MediaKind {
    pub const ALL: [Self; 2] = [Self::Anime, Self::Manga];

    /// The name AniList's API takes.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Anime => "ANIME",
            Self::Manga => "MANGA",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FuzzyDate {
    pub year: Option<i32>,
    pub month: Option<u32>,
    pub day: Option<u32>,
}

impl FuzzyDate {
    /// Its first day, as far as it's known.
    pub fn day(self) -> Option<NaiveDate> {
        let (month, day) = (self.month.unwrap_or(1), self.day.unwrap_or(1));
        NaiveDate::from_ymd_opt(self.year?, month, day)
    }

    /// Like `Mar 2026`.
    pub fn short(self) -> Option<String> {
        let format = if self.month.is_some() { "%b %Y" } else { "%Y" };
        Some(self.day()?.format(format).to_string())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Title {
    #[serde(deserialize_with = "or_default")]
    pub romaji: String,
    #[serde(deserialize_with = "or_default")]
    pub english: String,
    #[serde(deserialize_with = "or_default")]
    pub native: String,
    #[serde(deserialize_with = "or_default")]
    pub user_preferred: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CoverImage {
    #[serde(deserialize_with = "or_default")]
    pub extra_large: String,
    #[serde(deserialize_with = "or_default")]
    pub large: String,
    /// What it's mostly like, as `#e4a15d`.
    #[serde(deserialize_with = "or_default")]
    pub color: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AiringEpisode {
    pub airing_at: i64,
    pub episode: i32,
    pub media: Option<Arc<Media>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Named {
    #[serde(deserialize_with = "or_default")]
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Person {
    pub name: PersonName,
    pub image: PersonImage,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PersonName {
    #[serde(deserialize_with = "or_default")]
    pub full: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PersonImage {
    #[serde(deserialize_with = "or_default")]
    pub large: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CharacterEdge {
    #[serde(deserialize_with = "or_default")]
    pub role: String,
    pub node: Person,
    #[serde(deserialize_with = "or_default")]
    pub voice_actors: Vec<Person>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RelationEdge {
    #[serde(deserialize_with = "or_default")]
    pub relation_type: String,
    pub node: Option<Arc<Media>>,
}

/// Something it's about, and how much, in percent.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MediaTag {
    pub name: String,
    pub rank: Option<i32>,
    #[serde(deserialize_with = "or_default")]
    pub is_media_spoiler: bool,
}

/// Its place in one of AniList's charts.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Ranking {
    pub rank: i32,
    /// Like `most popular all time`.
    pub context: String,
    #[serde(deserialize_with = "or_default")]
    pub season: String,
    pub year: Option<i32>,
}

/// An episode at a streaming site, titled like "Episode 5 - Phantoms".
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StreamingEpisode {
    #[serde(deserialize_with = "or_default")]
    pub title: String,
    #[serde(deserialize_with = "or_default")]
    pub thumbnail: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Trailer {
    #[serde(deserialize_with = "or_default")]
    pub id: String,
    #[serde(deserialize_with = "or_default")]
    pub site: String,
    #[serde(deserialize_with = "or_default")]
    pub thumbnail: String,
}

impl Trailer {
    /// Where to watch it.
    pub fn address(&self) -> Option<String> {
        let is_part_of_id = |c: char| c.is_ascii_alphanumeric() || "-_".contains(c);
        if self.id.is_empty() || !self.id.chars().all(is_part_of_id) {
            return None;
        }
        match self.site.as_str() {
            "youtube" => Some(format!("https://www.youtube.com/watch?v={}", self.id)),
            "dailymotion" => Some(format!("https://www.dailymotion.com/video/{}", self.id)),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Recommendation {
    pub media_recommendation: Option<Arc<Media>>,
}

/// GraphQL's `{ nodes { … } }`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, bound(deserialize = "T: Deserialize<'de>"))]
pub struct Nodes<T> {
    pub nodes: Vec<T>,
}

impl<T> Default for Nodes<T> {
    fn default() -> Self {
        Self { nodes: Vec::new() }
    }
}

/// GraphQL's `{ edges { … } }`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, bound(deserialize = "T: Deserialize<'de>"))]
pub struct Edges<T> {
    pub edges: Vec<T>,
}

impl<T> Default for Edges<T> {
    fn default() -> Self {
        Self { edges: Vec::new() }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Media {
    pub id: MediaId,
    pub id_mal: Option<i64>,
    #[serde(rename = "type", deserialize_with = "or_default")]
    pub media_type: String,
    #[serde(deserialize_with = "or_default")]
    pub format: String,
    #[serde(deserialize_with = "or_default")]
    pub status: String,
    #[serde(deserialize_with = "or_default")]
    pub season: String,
    pub season_year: Option<i32>,
    pub episodes: Option<i32>,
    /// Minutes per episode.
    pub duration: Option<i32>,
    /// A manga's.
    pub chapters: Option<i32>,
    pub volumes: Option<i32>,
    /// Like `JP`.
    #[serde(deserialize_with = "or_default")]
    pub country_of_origin: String,
    #[serde(deserialize_with = "or_default")]
    pub is_adult: bool,
    pub title: Title,
    #[serde(deserialize_with = "or_default")]
    pub synonyms: Vec<String>,
    #[serde(deserialize_with = "or_default")]
    pub cover_image: CoverImage,
    #[serde(deserialize_with = "or_default")]
    pub banner_image: String,
    #[serde(deserialize_with = "or_default")]
    pub genres: Vec<String>,
    pub average_score: Option<i32>,
    pub mean_score: Option<i32>,
    #[serde(deserialize_with = "or_default")]
    pub popularity: i64,
    #[serde(deserialize_with = "or_default")]
    pub start_date: FuzzyDate,
    pub next_airing_episode: Option<AiringEpisode>,

    // Only on an anime's own page:
    #[serde(deserialize_with = "or_default")]
    pub description: String,
    #[serde(deserialize_with = "or_default")]
    pub source: String,
    #[serde(deserialize_with = "or_default")]
    pub studios: Nodes<Named>,
    #[serde(deserialize_with = "or_default")]
    pub relations: Edges<RelationEdge>,
    #[serde(deserialize_with = "or_default")]
    pub recommendations: Nodes<Recommendation>,
    #[serde(deserialize_with = "or_default")]
    pub characters: Edges<CharacterEdge>,
    #[serde(deserialize_with = "or_default")]
    pub end_date: FuzzyDate,
    #[serde(deserialize_with = "or_default")]
    pub tags: Vec<MediaTag>,
    #[serde(deserialize_with = "or_default")]
    pub rankings: Vec<Ranking>,
    pub trailer: Option<Trailer>,
    #[serde(deserialize_with = "or_default")]
    pub streaming_episodes: Vec<StreamingEpisode>,
}

impl Media {
    pub fn kind(&self) -> MediaKind {
        if self.media_type == "MANGA" {
            MediaKind::Manga
        } else {
            MediaKind::Anime
        }
    }

    /// Its page on AniList.
    pub fn address(&self) -> String {
        let kind = self.kind().as_str().to_lowercase();
        format!("https://anilist.co/{kind}/{}", self.id)
    }

    /// How many episodes or chapters it has, once AniList knows.
    pub fn length(&self) -> Option<i32> {
        let length = match self.kind() {
            MediaKind::Anime => self.episodes,
            MediaKind::Manga => self.chapters,
        };
        length.filter(|n| *n > 0)
    }

    /// The title in the language asked for, or another when there's none.
    pub fn title(&self, language: TitleLanguage) -> &str {
        let t = &self.title;
        let order = match language {
            TitleLanguage::English => [&t.english, &t.romaji, &t.user_preferred, &t.native],
            TitleLanguage::Romaji => [&t.romaji, &t.user_preferred, &t.english, &t.native],
        };
        crate::util::text::first_non_empty(order.map(String::as_str))
    }

    /// Every title AniList knows it by, without repeats.
    pub fn all_titles(&self) -> Vec<&str> {
        let t = &self.title;
        let mut titles: Vec<&str> = Vec::new();
        let named = [&t.english, &t.romaji, &t.user_preferred, &t.native];
        for title in named.into_iter().chain(&self.synonyms) {
            let title = title.trim();
            if !title.is_empty() && !titles.iter().any(|x| x.eq_ignore_ascii_case(title)) {
                titles.push(title);
            }
        }
        titles
    }

    /// The number of episodes, or how many aired so far when AniList doesn't
    /// know; 0 when neither is known. A manga's chapters likewise.
    pub fn total_episodes(&self) -> i32 {
        self.length()
            .or_else(|| self.aired_before_next())
            .unwrap_or(0)
    }

    /// How many episodes can be watched by now.
    pub fn aired_episodes(&self) -> i32 {
        match self.aired_before_next() {
            Some(aired) => aired,
            None if self.status == "NOT_YET_RELEASED" => 0,
            None => self.total_episodes(),
        }
    }

    fn aired_before_next(&self) -> Option<i32> {
        self.next_airing_episode
            .as_ref()
            .filter(|next| next.episode > 0)
            .map(|next| next.episode - 1)
    }

    pub fn year(&self) -> Option<i32> {
        self.season_year.or(self.start_date.year)
    }

    pub fn is_movie(&self) -> bool {
        self.format == "MOVIE"
    }

    pub fn cover(&self) -> &str {
        crate::util::text::first_non_empty([
            self.cover_image.extra_large.as_str(),
            &self.cover_image.large,
        ])
    }

    /// The wide picture, or the cover for anime without one.
    pub fn banner(&self) -> &str {
        crate::util::text::first_non_empty([self.banner_image.as_str(), self.cover()])
    }

    /// A copy without what only the anime's own page shows.
    pub fn lite(&self) -> Self {
        Self {
            description: String::new(),
            source: String::new(),
            studios: Nodes::default(),
            relations: Edges::default(),
            recommendations: Nodes::default(),
            characters: Edges::default(),
            streaming_episodes: Vec::new(),
            ..self.clone()
        }
    }
}

/// One of an anime's relations, as the watch order reads them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub id: MediaId,
    /// Like `PREQUEL`.
    pub relation: String,
}

/// An anime with its links to other anime.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Linked {
    pub media: Arc<Media>,
    pub links: Vec<Link>,
}

/// Where an anime is on the user's list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Status {
    Current,
    Repeating,
    #[default]
    Planning,
    Paused,
    Completed,
    Dropped,
}

impl Status {
    pub const ALL: [Self; 6] = [
        Self::Current,
        Self::Repeating,
        Self::Planning,
        Self::Paused,
        Self::Completed,
        Self::Dropped,
    ];

    /// The name AniList's API takes.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Current => "CURRENT",
            Self::Repeating => "REPEATING",
            Self::Planning => "PLANNING",
            Self::Paused => "PAUSED",
            Self::Completed => "COMPLETED",
            Self::Dropped => "DROPPED",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.as_str() == name)
    }

    pub fn label(self, kind: MediaKind) -> &'static str {
        match self {
            Self::Current if kind == MediaKind::Manga => "Reading",
            Self::Repeating if kind == MediaKind::Manga => "Rereading",
            Self::Current => "Watching",
            Self::Repeating => "Rewatching",
            Self::Planning => "Planning",
            Self::Paused => "Paused",
            Self::Completed => "Completed",
            Self::Dropped => "Dropped",
        }
    }

    pub fn is_watching(self) -> bool {
        matches!(self, Self::Current | Self::Repeating)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ListEntry {
    pub id: i64,
    pub media_id: MediaId,
    #[serde(deserialize_with = "or_default")]
    pub status: Status,
    #[serde(deserialize_with = "or_default")]
    pub progress: i32,
    /// 0 to 100, whatever format the account shows; 0 is no score.
    #[serde(deserialize_with = "or_default")]
    pub score: f64,
    #[serde(deserialize_with = "or_default")]
    pub repeat: i32,
    #[serde(deserialize_with = "or_default")]
    pub started_at: FuzzyDate,
    #[serde(deserialize_with = "or_default")]
    pub completed_at: FuzzyDate,
    #[serde(deserialize_with = "or_default")]
    pub updated_at: i64,
    #[serde(deserialize_with = "or_default")]
    pub media: Arc<Media>,
}

impl ListEntry {
    /// When it was finished, or last changed if that's not known.
    pub fn finished_at(&self) -> i64 {
        let day = self.completed_at.day();
        let start = day.map(|d| d.and_time(NaiveTime::MIN).and_utc().timestamp());
        start.unwrap_or(self.updated_at)
    }
}

/// The user's anime list. Shared behind an [`Arc`]: a change makes a new one.
#[derive(Debug, Clone, Default)]
pub struct Collection {
    entries: Vec<ListEntry>,
    by_media: HashMap<MediaId, usize>,
}

impl Collection {
    pub fn new(entries: impl IntoIterator<Item = ListEntry>) -> Self {
        let mut collection = Self::default();
        for entry in entries {
            // An anime on several lists (custom ones) comes several times.
            if entry.media.id != 0 && !collection.by_media.contains_key(&entry.media_id) {
                collection
                    .by_media
                    .insert(entry.media_id, collection.entries.len());
                collection.entries.push(entry);
            }
        }
        collection
    }

    pub fn entries(&self) -> &[ListEntry] {
        &self.entries
    }

    pub fn find(&self, id: MediaId) -> Option<&ListEntry> {
        self.by_media.get(&id).map(|i| &self.entries[*i])
    }

    /// What's being watched, the last changed first.
    pub fn watching(&self) -> Vec<&ListEntry> {
        let mut entries: Vec<_> = self.entries.iter().collect();
        entries.retain(|e| e.status.is_watching());
        entries.sort_by_key(|e| Reverse(e.updated_at));
        entries
    }

    /// What was finished, the latest first.
    pub fn completed(&self) -> Vec<&ListEntry> {
        let mut entries: Vec<_> = self.entries.iter().collect();
        entries.retain(|e| e.status == Status::Completed);
        entries.sort_by_key(|e| Reverse(e.finished_at()));
        entries
    }

    /// A copy in which `entry` takes the place of its anime's.
    pub fn with(&self, entry: ListEntry) -> Self {
        let mut copy = self.clone();
        if let Some(i) = copy.by_media.get(&entry.media_id) {
            copy.entries[*i] = entry;
        } else {
            copy.by_media.insert(entry.media_id, copy.entries.len());
            copy.entries.push(entry);
        }
        copy
    }

    pub fn without(&self, id: MediaId) -> Self {
        Self::new(self.entries.iter().filter(|e| e.media_id != id).cloned())
    }
}

/// A change to a list entry: only what's set changes.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct EntryUpdate {
    pub media_id: MediaId,
    pub status: Option<Status>,
    pub progress: Option<i32>,
    /// 0 to 100.
    pub score: Option<f64>,
    pub repeat: Option<i32>,
    pub started_at: Option<FuzzyDate>,
    pub completed_at: Option<FuzzyDate>,
}

/// What makes an entry as it is.
impl From<&ListEntry> for EntryUpdate {
    fn from(entry: &ListEntry) -> Self {
        Self {
            media_id: entry.media_id,
            status: Some(entry.status),
            progress: Some(entry.progress),
            score: Some(entry.score),
            repeat: Some(entry.repeat),
            started_at: Some(entry.started_at),
            completed_at: Some(entry.completed_at),
        }
    }
}

impl EntryUpdate {
    pub fn apply_to(&self, entry: &mut ListEntry) {
        if let Some(status) = self.status {
            entry.status = status;
        }
        if let Some(progress) = self.progress {
            entry.progress = progress;
        }
        if let Some(score) = self.score {
            entry.score = score;
        }
        if let Some(repeat) = self.repeat {
            entry.repeat = repeat;
        }
        if let Some(date) = self.started_at {
            entry.started_at = date;
        }
        if let Some(date) = self.completed_at {
            entry.completed_at = date;
        }
    }

    /// This update with `newer`'s fields over its own.
    pub fn merged_with(self, newer: Self) -> Self {
        Self {
            media_id: newer.media_id,
            status: newer.status.or(self.status),
            progress: newer.progress.or(self.progress),
            score: newer.score.or(self.score),
            repeat: newer.repeat.or(self.repeat),
            started_at: newer.started_at.or(self.started_at),
            completed_at: newer.completed_at.or(self.completed_at),
        }
    }

    /// This update without the fields that `other` has.
    pub fn without(self, other: &Self) -> Self {
        Self {
            media_id: self.media_id,
            status: self.status.filter(|_| other.status.is_none()),
            progress: self.progress.filter(|_| other.progress.is_none()),
            score: self.score.filter(|_| other.score.is_none()),
            repeat: self.repeat.filter(|_| other.repeat.is_none()),
            started_at: self.started_at.filter(|_| other.started_at.is_none()),
            completed_at: self.completed_at.filter(|_| other.completed_at.is_none()),
        }
    }

    pub fn is_empty(&self) -> bool {
        *self
            == Self {
                media_id: self.media_id,
                ..Self::default()
            }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Viewer {
    pub id: i64,
    pub name: String,
    pub avatar: Avatar,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Avatar {
    #[serde(deserialize_with = "or_default")]
    pub large: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_nulls_as_unknown() {
        let media: Media = serde_json::from_str(
            r#"{"id": 1, "format": null, "episodes": null, "bannerImage": null, "synonyms": null,
                "title": {"romaji": "Yama", "english": null}, "coverImage": {"large": "l"},
                "nextAiringEpisode": {"airingAt": 5, "episode": 4}}"#,
        )
        .unwrap();
        assert_eq!(media.title(TitleLanguage::English), "Yama");
        assert_eq!(media.total_episodes(), 3);
        assert_eq!(media.banner(), "l");
    }

    #[test]
    fn collection_changes_make_copies() {
        let entry = |id| ListEntry {
            media_id: id,
            media: Arc::new(Media {
                id,
                ..Media::default()
            }),
            ..ListEntry::default()
        };
        let list = Collection::new([entry(1), entry(2), entry(1)]);
        assert_eq!(list.entries().len(), 2);
        let watched = ListEntry {
            progress: 3,
            ..entry(2)
        };
        assert_eq!(list.with(watched).find(2).unwrap().progress, 3);
        assert_eq!(list.find(2).unwrap().progress, 0);
        assert!(list.without(1).find(1).is_none());
        assert!(list.without(1).find(2).is_some());
    }
}
