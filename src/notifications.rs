//! News: episodes that are out, new chapters, and what happened to downloads
//! and the library. Also on the desktop, while the window isn't in front.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::anilist::{AiringEpisode, ListEntry, MediaId, MediaKind, Status};
use crate::backend::Backend;
use crate::db::Db;
use crate::desktop::{Request, Wanted};
use crate::manga;
use crate::util::format::count;
use crate::util::unix_now;

const SYSTEM: &str = "notifications:system";
const AIRED: &str = "notifications:aired";
const SEEN: &str = "notifications:seen";
/// The last episode of each anime the user was told of.
const TOLD: &str = "notify:aired";

const WEEK: i64 = 7 * 24 * 3600;
const MONTH: i64 = 30 * 24 * 3600;

/// How often it's looked for.
const PAUSE: Duration = Duration::from_secs(600);

/// How many times it's looked for before the lists are fetched again too.
const LISTS_EVERY: u32 = 6;

const MAX_SYSTEM: usize = 50;
const MAX_SHOWS: usize = 40;

/// Something to know.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct News {
    pub title: String,
    pub text: String,
    pub image: String,
    pub at: i64,
    /// The anime or manga it's about.
    pub media: Option<(MediaKind, MediaId)>,
    pub is_bad: bool,
}

/// When each kind of news was last looked at.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default)]
struct Seen {
    shows: i64,
    system: i64,
}

/// All the news, the latest first, and how much of it is new.
#[derive(Default)]
pub struct AllNews {
    pub shows: Vec<News>,
    pub system: Vec<News>,
    pub new_shows: usize,
    pub new_system: usize,
}

#[derive(Default)]
pub struct Notifications {
    /// The user sees the window: there's no need to tell them elsewhere.
    is_in_front: AtomicBool,
    /// Held while the log is changed.
    log: Mutex<()>,
}

impl Notifications {
    pub fn set_in_front(&self, is_in_front: bool) {
        self.is_in_front.store(is_in_front, Ordering::Relaxed);
    }
}

/// Looks for news, for as long as the app runs.
pub fn start(backend: &Arc<Backend>) {
    let backend = Arc::downgrade(backend);
    let work = move || {
        for round in 1.. {
            {
                let Some(backend) = backend.upgrade() else {
                    return;
                };
                look_for_episodes(&backend);
                if round % LISTS_EVERY == 0 {
                    backend.sync_list();
                }
            }
            thread::sleep(PAUSE);
        }
    };
    if let Err(e) = thread::Builder::new().name("news".into()).spawn(work) {
        crate::log!("notifications: {e}");
    }
}

/// Keeps what happened, and says it on the desktop if that's wanted.
pub fn record(backend: &Backend, news: News, is_said: bool) {
    {
        let notifications = &backend.notifications;
        let _log = notifications
            .log
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut log: Vec<News> = backend.db.get_kv(SYSTEM).unwrap_or_default();
        log.insert(
            0,
            News {
                at: unix_now(),
                ..news.clone()
            },
        );
        log.truncate(MAX_SYSTEM);
        if let Err(e) = backend.db.set_kv(SYSTEM, &log) {
            crate::log!("notifications: {e}");
        }
    }
    backend.changed();
    if is_said {
        say(backend, &news);
    }
}

pub fn clear_system(backend: &Backend) {
    if let Err(e) = backend.db.delete_kv(SYSTEM) {
        crate::log!("notifications: {e}");
    }
    backend.changed();
}

/// The user looked at one kind of the news, or at both.
pub fn mark_seen(backend: &Backend, shows: bool, system: bool) {
    let mut seen: Seen = backend.db.get_kv(SEEN).unwrap_or_default();
    let now = unix_now();
    if shows {
        seen.shows = now;
    }
    if system {
        seen.system = now;
    }
    if let Err(e) = backend.db.set_kv(SEEN, &seen) {
        crate::log!("notifications: {e}");
    }
    backend.changed();
}

pub fn all(backend: &Backend) -> AllNews {
    let seen: Seen = backend.db.get_kv(SEEN).unwrap_or_default();
    let mut shows = episodes(backend);
    shows.extend(chapters(backend));
    shows.sort_by_key(|news| std::cmp::Reverse(news.at));
    shows.truncate(MAX_SHOWS);
    let system: Vec<News> = backend.db.get_kv(SYSTEM).unwrap_or_default();
    let new = |all: &[News], seen: i64| all.iter().filter(|news| news.at > seen).count();
    AllNews {
        new_shows: new(&shows, seen.shows),
        new_system: new(&system, seen.system),
        shows,
        system,
    }
}

/// The last week's episodes of the user's anime that they didn't watch yet.
fn episodes(backend: &Backend) -> Vec<News> {
    let aired: Vec<AiringEpisode> = backend.db.get_kv(AIRED).unwrap_or_default();
    let list = backend.anilist.list();
    let language = backend.settings().ui.title_language;
    let oldest = unix_now() - WEEK;
    aired
        .into_iter()
        .filter(|aired| aired.airing_at > oldest)
        .filter_map(|aired| {
            let media = aired.media?;
            let entry = list.find(media.id).filter(|e| is_followed(e))?;
            (entry.progress < aired.episode).then(|| News {
                title: media.title(language).to_owned(),
                text: format!("Episode {} is out", aired.episode),
                image: media.cover().to_owned(),
                at: aired.airing_at,
                media: Some((MediaKind::Anime, media.id)),
                is_bad: false,
            })
        })
        .collect()
}

/// Whether new episodes of it are news.
fn is_followed(entry: &ListEntry) -> bool {
    entry.status.is_watching() || matches!(entry.status, Status::Planning | Status::Paused)
}

fn chapters(backend: &Backend) -> Vec<News> {
    let list = backend.anilist.manga_list();
    let reading: Vec<&ListEntry> = list
        .entries()
        .iter()
        .filter(|e| e.status.is_watching())
        .collect();
    let language = backend.settings().ui.title_language;
    let oldest = unix_now() - MONTH;
    let new = manga::new_chapters(backend, &reading);
    reading
        .into_iter()
        .filter_map(|entry| {
            let (chapters, at) = new.get(&entry.media_id).filter(|(_, at)| *at > oldest)?;
            let chapters = count((*chapters).max(0) as usize, "new chapter");
            Some(News {
                title: entry.media.title(language).to_owned(),
                text: chapters,
                image: entry.media.cover().to_owned(),
                at: *at,
                media: Some((MediaKind::Manga, entry.media_id)),
                is_bad: false,
            })
        })
        .collect()
}

fn look_for_episodes(backend: &Backend) {
    let list = backend.anilist.list();
    let followed = list.entries().iter().filter(|e| is_followed(e));
    let ids: Vec<MediaId> = followed
        .filter(|e| e.media.status != "FINISHED" || has_just_ended(e))
        .map(|e| e.media_id)
        .collect();
    let aired = match backend.anilist.aired(&ids, unix_now() - WEEK) {
        Ok(aired) => aired,
        Err(e) => return crate::log!("notifications: {e}"),
    };
    if let Err(e) = backend.db.set_kv(AIRED, &aired) {
        crate::log!("notifications: {e}");
    }
    backend.changed();
    let language = backend.settings().ui.title_language;
    for (entry, first, last) in untold(&backend.db, list.entries(), &aired) {
        let text = if first == last {
            format!("Episode {last} is out.")
        } else {
            format!("Episodes {first}–{last} are out.")
        };
        if backend.settings().notify.new_episodes {
            let news = News {
                title: entry.media.title(language).to_owned(),
                text,
                media: Some((MediaKind::Anime, entry.media_id)),
                ..News::default()
            };
            say(backend, &news);
        }
    }
}

/// Whether its last episode may be from the last week. AniList's copy of it
/// doesn't say when it ended, but who follows it got on not long ago.
fn has_just_ended(entry: &ListEntry) -> bool {
    unix_now() - entry.updated_at < 5 * WEEK
}

/// The anime being watched that have episodes the user wasn't told of, from
/// which to which. Those seen for the first time are only noted.
fn untold<'e>(
    db: &Db,
    entries: &'e [ListEntry],
    aired: &[AiringEpisode],
) -> Vec<(&'e ListEntry, i32, i32)> {
    let mut latest: HashMap<MediaId, i32> = HashMap::new();
    for aired in aired {
        if let Some(media) = &aired.media {
            let last = latest.entry(media.id).or_default();
            *last = (*last).max(aired.episode);
        }
    }
    let known: Option<HashMap<MediaId, i32>> = db.get_kv(TOLD);
    let is_first = known.is_none();
    let mut told = known.unwrap_or_default();
    let mut untold = Vec::new();
    for entry in entries.iter().filter(|e| e.status.is_watching()) {
        let Some(last) = latest.get(&entry.media_id) else {
            continue;
        };
        // One that wasn't there the last time was put on the list since, or
        // it's its first episode.
        let before = told.insert(entry.media_id, *last).unwrap_or(last - 1);
        let first = before.max(entry.progress) + 1;
        if !is_first && first <= *last {
            untold.push((entry, first, *last));
        }
    }
    if let Err(e) = db.set_kv(TOLD, &told) {
        crate::log!("notifications: {e}");
    }
    untold
}

/// Says something on the desktop, unless the user sees the window. A click
/// on it shows the window, and what it's about.
pub fn say(backend: &Backend, news: &News) {
    if backend.notifications.is_in_front.load(Ordering::Relaxed) {
        return;
    }
    let shown = notify_rust::Notification::new()
        .appname("Sabiko")
        .icon("sabiko")
        .summary(&news.title)
        .body(&news.text)
        .action("default", "Open")
        .show();
    let shown = match shown {
        Ok(shown) => shown,
        Err(e) => return crate::log!("notifications: {e}"),
    };
    let ask = backend.asker();
    let request = Request::Open(news.media.map(|(kind, id)| Wanted::Page(kind, id)));
    thread::spawn(move || {
        shown.wait_for_action(|action| {
            if action == "default" {
                ask(request);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anilist::Media;

    #[test]
    fn tells_of_each_episode_once() {
        let db = Db::in_memory();
        let media = |id| {
            Arc::new(Media {
                id,
                ..Media::default()
            })
        };
        let entry = |id, status, progress| ListEntry {
            media_id: id,
            status,
            progress,
            media: media(id),
            ..ListEntry::default()
        };
        let aired = |id, episode| AiringEpisode {
            airing_at: 1,
            episode,
            media: Some(media(id)),
        };
        let list = [
            entry(1, Status::Current, 3),
            entry(2, Status::Paused, 0),
            entry(3, Status::Current, 9),
        ];
        let told = |aired: &[AiringEpisode]| -> Vec<(MediaId, i32, i32)> {
            let untold = untold(&db, &list, aired).into_iter();
            untold.map(|(e, a, b)| (e.media_id, a, b)).collect()
        };
        assert_eq!(told(&[aired(1, 4), aired(2, 1)]), []);
        assert_eq!(told(&[aired(1, 4)]), []);
        let later = [aired(1, 5), aired(1, 6), aired(2, 2), aired(3, 9)];
        assert_eq!(told(&later), [(1, 5, 6)]);
        assert_eq!(told(&later), []);
    }
}
