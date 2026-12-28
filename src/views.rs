//! What the pages show, put together from the list, library and history.

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::anilist::{Collection, ListEntry, Media, MediaId, Status};
use crate::backend::Backend;
use crate::episodes::{self, Episodes};
use crate::history::Watched;
use crate::library::{Index, Kind, LocalFile};
use crate::manga;
use crate::notifications::{self, AllNews};
use crate::settings::TitleLanguage;
use crate::shelf::Shelf;
use crate::util::text::first_non_empty;
use crate::util::{Result, unix_now};

/// An episode watched this far doesn't come up to continue any more.
const MOSTLY_WATCHED: f64 = 0.85;

const MAX_CONTINUE: usize = 24;

/// An anime in a row or grid.
#[derive(Clone)]
pub struct Card {
    pub media: Arc<Media>,
    pub entry: Option<ListEntry>,
    /// How many of its episodes are here.
    pub episodes_here: usize,
    /// How many of a manga's chapters came that weren't read yet.
    pub new_chapters: i32,
    /// When it was last watched here, and when its place on the list changed.
    last_activity: (i64, i64),
}

/// What cards can be sorted by.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Order {
    #[default]
    Activity,
    Title,
    Score,
    Progress,
    /// The next episode to air first.
    Airing,
}

impl Order {
    /// Sorts cards that were by activity already, which is kept where they
    /// don't differ.
    pub fn sort(self, cards: &mut [&Card], language: TitleLanguage) {
        let progress = |card: &Card| card.entry.as_ref().map_or(0, |e| e.progress);
        let score = |card: &Card| card.entry.as_ref().map_or(0.0, |e| e.score);
        match self {
            Self::Activity => {}
            Self::Title => {
                cards.sort_by_cached_key(|card| card.media.title(language).to_lowercase());
            }
            Self::Score => cards.sort_by(|a, b| score(b).total_cmp(&score(a))),
            Self::Progress => cards.sort_by_key(|card| Reverse(progress(card))),
            Self::Airing => cards.sort_by_key(|card| {
                let next = card.media.next_airing_episode.as_ref();
                next.map_or(i64::MAX, |next| next.airing_at)
            }),
        }
    }
}

/// An anime to go on with.
#[derive(Clone)]
pub struct ContinueItem {
    pub media: Arc<Media>,
    pub episode: i32,
    pub title: String,
    pub image: String,
    /// How much of the episode was watched, 0 to 1.
    pub watched: f32,
    /// Where it was left, in seconds, and how many come after that; 0 when it
    /// wasn't started.
    pub resume_at: f64,
    pub left: f64,
    pub is_here: bool,
}

#[derive(Default)]
pub struct Home {
    pub to_continue: Vec<ContinueItem>,
    /// Anime by status, the way the lists page has them.
    pub lists: HashMap<Status, Vec<Card>>,
    /// Anime with files here, with or without being on the list.
    pub library: Vec<Card>,
    /// How many more there are that AniList couldn't be asked about yet, and
    /// how many it doesn't have.
    pub unknown: usize,
    pub gone: usize,
    /// The same with what's on the disk.
    pub shelf: Arc<Shelf>,
    /// Manga by status.
    pub manga: HashMap<Status, Vec<Card>>,
    pub news: AllNews,
}

impl Home {
    /// Those on one of the lists; the one being watched has the rewatched too.
    pub fn listed(&self, status: Status) -> Vec<&Card> {
        let list = |status| self.lists.get(&status).into_iter().flatten();
        let again = (status == Status::Current).then_some(Status::Repeating);
        let again = again.into_iter().flat_map(list);
        list(status).chain(again).collect()
    }

    /// The manga being read, the last read first.
    pub fn reading(&self) -> Vec<&Card> {
        let list = |status| self.manga.get(&status).into_iter().flatten();
        let reading = list(Status::Current).chain(list(Status::Repeating));
        let mut reading: Vec<_> = reading.collect();
        reading.sort_by_key(|card| Reverse(card.last_activity));
        reading
    }
}

/// Everything about the user's own anime.
pub fn home(backend: &Backend) -> Home {
    let list = backend.anilist.list();
    let files = backend.files();
    let history = backend.history.all();
    let mut last_watched: HashMap<MediaId, i64> = HashMap::new();
    for watched in &history {
        last_watched
            .entry(watched.media_id)
            .or_insert(watched.updated_at);
    }
    let language = backend.settings().ui.title_language;

    let others: Vec<MediaId> = files
        .media_ids()
        .filter(|id| list.find(*id).is_none())
        .collect();
    let asked = others;
    let others = backend.anilist.media_batch(&asked);
    let missing = asked.into_iter().filter(|id| !others.contains_key(id));
    let (gone, unknown): (Vec<MediaId>, Vec<MediaId>) =
        missing.partition(|id| backend.anilist.is_gone(*id));
    let card = |media: &Arc<Media>, entry: Option<&ListEntry>| {
        let here = files.episodes(media.id);
        let updated = entry.map_or(0, |e| e.updated_at);
        Card {
            media: Arc::clone(media),
            entry: entry.cloned(),
            episodes_here: here.len(),
            new_chapters: 0,
            last_activity: (last_watched.get(&media.id).copied().unwrap_or(0), updated),
        }
    };

    let mut lists: HashMap<Status, Vec<Card>> = HashMap::new();
    let mut library: Vec<Card> = others.values().map(|m| card(m, None)).collect();
    for entry in list.entries() {
        let card = card(&entry.media, Some(entry));
        if !files.files(entry.media_id).is_empty() {
            library.push(card.clone());
        }
        lists.entry(entry.status).or_default().push(card);
    }
    for cards in lists.values_mut() {
        sort_by_activity(cards, language);
    }
    sort_by_activity(&mut library, language);
    let shelved = library
        .iter()
        .map(|c| (Arc::clone(&c.media), c.entry.clone()));
    let shelf = Arc::new(Shelf::new(shelved, &files));
    Home {
        to_continue: to_continue(backend, &list, &files, &history),
        lists,
        library,
        unknown: unknown.len(),
        gone: gone.len(),
        shelf,
        manga: manga_lists(backend, language),
        news: notifications::all(backend),
    }
}

fn manga_lists(backend: &Backend, language: TitleLanguage) -> HashMap<Status, Vec<Card>> {
    let mut lists: HashMap<Status, Vec<Card>> = HashMap::new();
    if !backend.settings().manga.enabled {
        return lists;
    }
    let list = backend.anilist.manga_list();
    let is_read = |e: &&ListEntry| e.status.is_watching();
    let reading: Vec<_> = list.entries().iter().filter(is_read).collect();
    let new = manga::new_chapters(backend, &reading);
    for entry in list.entries() {
        lists.entry(entry.status).or_default().push(Card {
            media: Arc::clone(&entry.media),
            entry: Some(entry.clone()),
            episodes_here: 0,
            new_chapters: new.get(&entry.media_id).map_or(0, |(count, _)| *count),
            last_activity: (0, entry.updated_at),
        });
    }
    for cards in lists.values_mut() {
        sort_by_activity(cards, language);
    }
    lists
}

fn sort_by_activity(cards: &mut [Card], language: TitleLanguage) {
    cards.sort_by_cached_key(|c| {
        let title = c.media.title(language).to_lowercase();
        (Reverse(c.last_activity), title)
    });
}

/// What was removed from "Continue watching": the episode it was at, and
/// when. It stays away until either changes.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Hidden {
    episode: i32,
    hidden_at: i64,
}

const HIDDEN: &str = "continue-hidden";

/// Takes an anime off "Continue watching" while it's at this episode.
pub fn hide_from_continue(backend: &Backend, id: MediaId, episode: i32) -> Result<()> {
    let mut hidden: HashMap<MediaId, Hidden> = backend.db.get_kv(HIDDEN).unwrap_or_default();
    hidden.insert(
        id,
        Hidden {
            episode,
            hidden_at: unix_now(),
        },
    );
    backend.db.set_kv(HIDDEN, &hidden)?;
    backend.changed();
    Ok(())
}

/// Puts an anime back that was taken off "Continue watching".
pub fn show_in_continue(backend: &Backend, id: MediaId) -> Result<()> {
    let mut hidden: HashMap<MediaId, Hidden> = backend.db.get_kv(HIDDEN).unwrap_or_default();
    hidden.remove(&id);
    backend.db.set_kv(HIDDEN, &hidden)?;
    backend.changed();
    Ok(())
}

fn to_continue(
    backend: &Backend,
    list: &Collection,
    files: &Index,
    history: &[Watched],
) -> Vec<ContinueItem> {
    let hidden: HashMap<MediaId, Hidden> = backend.db.get_kv(HIDDEN).unwrap_or_default();
    let by_episode: HashMap<(MediaId, i32), &Watched> = history
        .iter()
        .map(|w| ((w.media_id, w.episode), w))
        .collect();
    let mut last_watched: HashMap<MediaId, i64> = HashMap::new();
    let mut seen = HashSet::new();
    let mut candidates: Vec<(Arc<Media>, i32, i64)> = Vec::new();

    for watched in history {
        last_watched
            .entry(watched.media_id)
            .or_insert(watched.updated_at);
    }
    // What's being watched, here or anywhere else on the account…
    for entry in list.entries().iter().filter(|e| e.status.is_watching()) {
        let watched = |episode| by_episode.get(&(entry.media_id, episode)).copied();
        let episode = after_progress(entry.progress, watched);
        let last = last_watched.get(&entry.media_id).copied().unwrap_or(0);
        seen.insert(entry.media_id);
        candidates.push((
            Arc::clone(&entry.media),
            episode,
            last.max(entry.updated_at),
        ));
    }
    // …and what was played here without being on that list.
    for watched in history {
        if !seen.insert(watched.media_id) || candidates.len() > 2 * MAX_CONTINUE {
            continue;
        }
        if let Some(media) = backend.anilist.known_media(watched.media_id)
            && backend.anilist.is_allowed(media.id)
        {
            candidates.push((media, after_watching(watched), watched.updated_at));
        }
    }

    candidates.retain(|(media, episode, last)| {
        let was_hidden = hidden.get(&media.id).is_some_and(|h| {
            h.episode == *episode
                && last_watched.get(&media.id).copied().unwrap_or(0) <= h.hidden_at
                && *last <= h.hidden_at
        });
        *episode > 0 && can_watch(media, *episode) && !was_hidden
    });
    candidates.sort_by_key(|(.., last)| Reverse(*last));
    candidates.truncate(MAX_CONTINUE);
    candidates
        .into_iter()
        .map(|(media, episode, _)| {
            let info = episodes::known(&backend.db, media.id);
            let info = info.as_ref().and_then(|e| e.get(episode));
            let watched = by_episode
                .get(&(media.id, episode))
                .filter(|w| w.resume_at() > 0.0);
            ContinueItem {
                title: info.map(|i| i.title.clone()).unwrap_or_default(),
                image: first_non_empty([info.map_or("", |i| i.image.as_str()), media.banner()])
                    .to_owned(),
                watched: watched.map_or(0.0, |w| w.share() as f32),
                resume_at: watched.map_or(0.0, |w| w.position),
                left: watched.map_or(0.0, |w| w.duration - w.position),
                is_here: files.episode(media.id, episode).is_some(),
                media,
                episode,
            }
        })
        .collect()
}

/// The episode to go on with at this progress: the next, unless the last was
/// counted before it was over and nothing came after it.
fn after_progress<'w>(progress: i32, watched: impl Fn(i32) -> Option<&'w Watched>) -> i32 {
    let left_unfinished = watched(progress + 1).is_none()
        && watched(progress).is_some_and(|w| w.share() < MOSTLY_WATCHED);
    progress + i32::from(!left_unfinished)
}

/// The episode to go on with after playing one that no list counts.
fn after_watching(watched: &Watched) -> i32 {
    watched.episode + i32::from(watched.share() >= MOSTLY_WATCHED)
}

/// Whether an episode exists, and aired.
fn can_watch(media: &Media, episode: i32) -> bool {
    let (total, aired) = (media.total_episodes(), media.aired_episodes());
    (total == 0 || episode <= total)
        && (media.status != "RELEASING" || aired == 0 || episode <= aired)
}

/// Why an episode can be skipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tag {
    /// It isn't in the manga, and changes nothing.
    Filler,
    Recap,
}

/// One of an anime's episodes.
#[derive(Clone, Default)]
pub struct EpisodeView {
    pub number: i32,
    pub title: String,
    pub image: String,
    pub summary: String,
    pub air_date: String,
    /// Minutes.
    pub runtime: i32,
    pub file: Option<LocalFile>,
    pub is_watched: bool,
    pub has_aired: bool,
    /// It can be skipped.
    pub tag: Option<Tag>,
    /// How much of it was watched, 0 to 1, while it's not done.
    pub progress: f32,
    /// Where to go on in it, in seconds.
    pub resume_at: f64,
}

/// An anime's page.
pub struct EntryView {
    pub media: Arc<Media>,
    pub entry: Option<ListEntry>,
    pub episodes: Vec<EpisodeView>,
    /// Files next to the episodes: specials, then openings and the like.
    pub others: Vec<LocalFile>,
    /// The episode to watch next, unless it's all watched.
    pub next: Option<i32>,
}

impl EntryView {
    /// How many episodes were watched.
    pub fn progress(&self) -> i32 {
        self.entry.as_ref().map_or(0, |e| e.progress)
    }

    pub fn next_episode(&self) -> Option<&EpisodeView> {
        let next = self.next?;
        self.episodes.iter().find(|e| e.number == next)
    }

    /// Where the episodes are: here, on other computers, or both.
    pub fn whereabouts(&self) -> String {
        let files = || self.episodes.iter().filter_map(|e| e.file.as_ref());
        let hosts: BTreeSet<_> = files().filter_map(|f| f.host.as_ref()).collect();
        if hosts.is_empty() {
            return "downloaded".to_owned();
        }
        let hosts: Vec<_> = hosts.into_iter().map(|h| h.name.as_str()).collect();
        let hosts = hosts.join(", ");
        match files().any(|f| f.host.is_none()) {
            true => format!("downloaded · some on {hosts}"),
            false => format!("available · on {hosts}"),
        }
    }
}

/// Puts an anime's page together from what's known of it.
pub fn entry(backend: &Backend, media: Arc<Media>, info: &Episodes) -> EntryView {
    let id = media.id;
    let entry = backend.anilist.list().find(id).cloned();
    let progress = entry.as_ref().map_or(0, |e| e.progress);
    let files = backend.files();
    let history = backend.history.of(id);

    let here = files.episodes(id);
    let last_here = here.last().copied().unwrap_or(0);
    let total = media.total_episodes();
    let known = if total > 0 {
        total
    } else {
        info.count() as i32
    };
    let single = i32::from(media.is_movie());
    let aired = media.aired_episodes();
    let has_aired = |n| {
        let unknown = aired == 0 && media.status != "NOT_YET_RELEASED";
        unknown || n <= aired || matches!(media.status.as_str(), "FINISHED" | "CANCELLED")
    };
    let episodes: Vec<EpisodeView> = (1..=known.max(last_here).max(single))
        .map(|number| {
            let info = info.get(number).cloned().unwrap_or_default();
            let file = files.episode(id, number).cloned();
            let watched = history.get(&number).filter(|w| w.resume_at() > 0.0);
            EpisodeView {
                number,
                title: info.title,
                image: first_non_empty([&*info.image, media.banner()]).to_owned(),
                summary: info.summary,
                air_date: info.air_date,
                runtime: if info.runtime > 0 {
                    info.runtime
                } else {
                    media.duration.unwrap_or(0)
                },
                is_watched: number <= progress,
                has_aired: file.is_some() || has_aired(number),
                tag: None,
                progress: watched.map_or(0.0, |w| w.share() as f32),
                resume_at: watched.map_or(0.0, |w| w.resume_at()),
                file,
            }
        })
        .collect();

    let count = episodes.len() as i32;
    let is_completed = entry
        .as_ref()
        .is_some_and(|e| e.status == Status::Completed);
    let last_watched = history.values().max_by_key(|w| w.updated_at);
    let go_on_with = match last_watched.filter(|_| entry.is_none()) {
        Some(watched) => after_watching(watched),
        None => after_progress(progress, |n| history.get(&n)),
    };
    let next = match go_on_with {
        n if n <= count => Some(n),
        // Done: there's only watching it again.
        _ if is_completed && count > 0 => Some(1),
        _ => None,
    };
    EntryView {
        others: files
            .files(id)
            .iter()
            .filter(|f| f.kind != Kind::Main || f.episode == 0)
            .cloned()
            .collect(),
        media,
        entry,
        episodes,
        next,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watched(episode: i32, position: f64) -> Watched {
        Watched {
            media_id: 1,
            episode,
            position,
            duration: 1400.0,
            updated_at: 0,
        }
    }

    #[test]
    fn goes_on_where_it_was_left() {
        let next = |progress, history: &[Watched]| {
            after_progress(progress, |n| history.iter().find(|w| w.episode == n))
        };
        assert_eq!(next(0, &[]), 1);
        assert_eq!(next(3, &[watched(3, 1390.0)]), 4);
        // Marked as watched early, then closed halfway.
        assert_eq!(next(3, &[watched(3, 700.0)]), 3);
        // The one after it was started already.
        assert_eq!(next(3, &[watched(3, 700.0), watched(4, 60.0)]), 4);
    }

    #[test]
    fn goes_on_without_a_list() {
        assert_eq!(after_watching(&watched(2, 500.0)), 2);
        assert_eq!(after_watching(&watched(2, 1390.0)), 3);
    }
}
