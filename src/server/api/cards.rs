//! Anime and manga as the page has them in its rows and grids.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::anilist::{Collection, ListEntry, Media, MediaKind};
use crate::backend::Backend;
use crate::library::Index;
use crate::settings::TitleLanguage;
use crate::views::{Card, ContinueItem};

/// What's known of every anime, to not look it up for each.
pub struct Cards {
    language: TitleLanguage,
    anime: Arc<Collection>,
    manga: Arc<Collection>,
    files: Arc<Index>,
}

impl Cards {
    pub fn new(backend: &Backend) -> Self {
        Self {
            language: backend.settings().ui.title_language,
            anime: backend.anilist.list(),
            manga: backend.anilist.manga_list(),
            files: backend.files(),
        }
    }

    pub fn title<'a>(&self, media: &'a Media) -> &'a str {
        media.title(self.language)
    }

    pub fn entry(&self, media: &Media) -> Option<&ListEntry> {
        let list = match media.kind() {
            MediaKind::Anime => &self.anime,
            MediaKind::Manga => &self.manga,
        };
        list.find(media.id)
    }

    pub fn of(&self, media: &Media) -> Value {
        let next = media.next_airing_episode.as_ref();
        json!({
            "id": media.id,
            "kind": media.kind(),
            "title": self.title(media),
            "titles": media.all_titles(),
            "cover": media.cover(),
            "banner": media.banner(),
            "format": media.format,
            "status": media.status,
            "season": media.season,
            "year": media.year(),
            "score": media.average_score,
            "genres": media.genres,
            "count": media.total_episodes(),
            "aired": media.aired_episodes(),
            "next": next.map(|n| json!({"episode": n.episode, "at": n.airing_at})),
            "entry": self.entry(media).map(entry),
            "here": self.files.episodes(media.id).len(),
        })
    }

    pub fn all<'a>(&self, media: impl IntoIterator<Item = &'a Arc<Media>>) -> Vec<Value> {
        media.into_iter().map(|media| self.of(media)).collect()
    }

    /// The user's own, with what's new of them.
    pub fn mine<'a>(&self, cards: impl IntoIterator<Item = &'a Card>) -> Vec<Value> {
        let card = |card: &Card| {
            let mut value = self.of(&card.media);
            value["newChapters"] = card.new_chapters.into();
            value
        };
        cards.into_iter().map(card).collect()
    }

    pub fn to_continue(&self, item: &ContinueItem) -> Value {
        json!({
            "media": self.of(&item.media),
            "episode": item.episode,
            "title": item.title,
            "image": item.image,
            "watched": item.watched,
            "resumeAt": item.resume_at,
            "left": item.left,
            "runtime": item.media.duration,
            "isHere": item.is_here,
        })
    }
}

/// Where something is on the user's list.
fn entry(entry: &ListEntry) -> Value {
    json!({
        "status": entry.status,
        "progress": entry.progress,
        "score": entry.score,
        "repeat": entry.repeat,
    })
}
