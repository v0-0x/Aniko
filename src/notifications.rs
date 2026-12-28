//! News: about what's on the lists, and what Sabiko did or needs. Also on the
//! desktop, while the window isn't in front.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::anilist::{Addition, AiringEpisode, ListEntry, Media, MediaId, MediaKind, Status};
use crate::backend::Backend;
use crate::db::Db;
use crate::desktop::{Request, Wanted, notice};
use crate::manga;
use crate::util::format::count;
use crate::util::unix_now;

const SYSTEM: &str = "notifications:system";
const AIRED: &str = "notifications:aired";
const SEEN: &str = "notifications:seen";
/// What AniList told of additions, and to whom.
const RELATED: &str = "notifications:related";
/// The last version the user was told of.
const VERSION: &str = "notifications:version";
/// The last episode of each anime the user was told of.
const TOLD: &str = "notify:aired";

const WEEK: i64 = 7 * 24 * 3600;
const MONTH: i64 = 30 * 24 * 3600;

/// How often it's looked for.
const PAUSE: Duration = Duration::from_secs(600);

/// How many times it's looked for before the lists are fetched again too.
const LISTS_EVERY: u32 = 6;

/// The same again this soon isn't kept twice.
const SAME_WITHIN: i64 = 600;

const MAX_SYSTEM: usize = 50;
const MAX_SHOWS: usize = 40;
const MAX_SAID: usize = 20;

/// What a piece of news is about: how it's marked, and where it leads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Topic {
    /// Something of the lists. Also what was kept before there were these.
    #[default]
    Show,
    Downloaded,
    DownloadFailed,
    Scan,
    ScanFailed,
    AutoDownload,
    Update,
    /// Changes to the lists wait for AniList.
    Waiting,
    Error,
}

impl Topic {
    /// Something went wrong.
    pub fn is_bad(self) -> bool {
        matches!(self, Self::DownloadFailed | Self::ScanFailed | Self::Error)
    }
}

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
    pub topic: Topic,
}

/// The two lists of news.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum List {
    /// About the user's anime and manga.
    #[default]
    Shows,
    /// What Sabiko did or needs.
    System,
}

/// Up to when the news of each list was looked at.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default)]
struct Seen {
    shows: i64,
    system: i64,
}

impl Seen {
    fn of(&mut self, list: List) -> &mut i64 {
        match list {
            List::Shows => &mut self.shows,
            List::System => &mut self.system,
        }
    }
}

/// All the news, the latest first, and how much of it is new.
#[derive(Default)]
pub struct AllNews {
    shows: Vec<News>,
    system: Vec<News>,
    seen: Seen,
}

impl AllNews {
    pub fn of(&self, list: List) -> &[News] {
        match list {
            List::Shows => &self.shows,
            List::System => &self.system,
        }
    }

    /// Up to when this list was looked at.
    pub fn seen(&self, list: List) -> i64 {
        *{ self.seen }.of(list)
    }

    pub fn new_count(&self, list: List) -> usize {
        let seen = self.seen(list);
        self.of(list).iter().filter(|news| news.at > seen).count()
    }
}

#[derive(Default)]
pub struct Notifications {
    /// The user sees the window: there's no need to tell them elsewhere.
    is_in_front: AtomicBool,
    /// Held while the log is changed.
    log: Mutex<()>,
    /// What was said last, for the pages of browsers: each with its number.
    said: Mutex<Vec<(i64, News)>>,
}

impl Notifications {
    pub fn set_in_front(&self, is_in_front: bool) {
        self.is_in_front.store(is_in_front, Ordering::Relaxed);
    }

    /// What was said since what has that number, the last one last.
    pub fn said_after(&self, number: i64) -> Vec<(i64, News)> {
        let said = self.said.lock().unwrap_or_else(PoisonError::into_inner);
        let new = said.iter().filter(|(n, _)| *n > number);
        new.cloned().collect()
    }

    /// Its number is the time, so that they go on after a restart.
    fn keep_said(&self, news: &News, now: i64) {
        let mut said = self.said.lock().unwrap_or_else(PoisonError::into_inner);
        let last = said.last().map_or(0, |(number, _)| *number);
        let news = News {
            at: now,
            ..news.clone()
        };
        said.push((now.max(last + 1), news));
        if said.len() > MAX_SAID {
            said.remove(0);
        }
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
                look_for_additions(&backend);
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
    if !change_log(backend, |log| add(log, news.clone(), unix_now())) {
        return;
    }
    if is_said {
        say(backend, &news);
    }
}

/// Changes what's kept of the system's news. `change` says whether it did.
fn change_log(backend: &Backend, change: impl FnOnce(&mut Vec<News>) -> bool) -> bool {
    {
        let _log = backend
            .notifications
            .log
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut log: Vec<News> = backend.db.get_kv(SYSTEM).unwrap_or_default();
        if !change(&mut log) {
            return false;
        }
        if let Err(e) = backend.db.set_kv(SYSTEM, &log) {
            crate::log!("notifications: {e}");
        }
    }
    backend.changed();
    true
}

/// Puts news first, unless the same is there from a moment ago.
fn add(log: &mut Vec<News>, news: News, now: i64) -> bool {
    let is_same = |old: &News| {
        let what = |news: &News| (news.topic, news.media);
        let words = |news: &News| (news.title.clone(), news.text.clone());
        now - old.at < SAME_WITHIN && what(old) == what(&news) && words(old) == words(&news)
    };
    if log.iter().any(is_same) {
        return false;
    }
    log.insert(0, News { at: now, ..news });
    log.truncate(MAX_SYSTEM);
    true
}

/// Says once that there's a new version.
pub fn tell_of_version(backend: &Backend, version: &str) {
    if backend.db.get_kv::<String>(VERSION).as_deref() == Some(version) {
        return;
    }
    if let Err(e) = backend.db.set_kv(VERSION, version) {
        crate::log!("notifications: {e}");
    }
    let news = News {
        title: "Update available".to_owned(),
        text: format!("Aniko {version}"),
        topic: Topic::Update,
        ..News::default()
    };
    record(backend, news, false);
}

/// Has the news say that changes wait for AniList for as long as they do.
pub fn note_waiting(backend: &Backend) {
    let anilist = &backend.anilist;
    let waits = anilist.viewer().is_some() && anilist.queued_count() > 0;
    change_log(backend, |log| {
        if waits == log.iter().any(|news| news.topic == Topic::Waiting) {
            return false;
        }
        log.retain(|news| news.topic != Topic::Waiting);
        let news = News {
            title: "AniList".to_owned(),
            text: "List changes wait to be sent".to_owned(),
            topic: Topic::Waiting,
            ..News::default()
        };
        if waits {
            add(log, news, unix_now());
        }
        true
    });
}

pub fn clear_system(backend: &Backend) {
    change_log(backend, |log| {
        log.clear();
        true
    });
}

/// The user looked at a list, whose latest was from this time.
pub fn mark_seen(backend: &Backend, list: List, at: i64) {
    let mut seen: Seen = backend.db.get_kv(SEEN).unwrap_or_default();
    let last = seen.of(list);
    if at <= *last {
        return;
    }
    *last = at;
    if let Err(e) = backend.db.set_kv(SEEN, &seen) {
        crate::log!("notifications: {e}");
    }
    backend.changed();
}

pub fn all(backend: &Backend) -> AllNews {
    let mut shows = episodes(backend);
    shows.extend(chapters(backend));
    shows.extend(related(backend));
    shows.sort_by_key(|news| std::cmp::Reverse(news.at));
    shows.truncate(MAX_SHOWS);
    AllNews {
        shows,
        system: backend.db.get_kv(SYSTEM).unwrap_or_default(),
        seen: backend.db.get_kv(SEEN).unwrap_or_default(),
    }
}

/// Whether the user wants to see it.
fn is_wanted(backend: &Backend, media: &Media) -> bool {
    let settings = backend.settings();
    let is_manga = media.kind() == MediaKind::Manga;
    !(settings.ui.hide_adult && media.is_adult) && (settings.manga.enabled || !is_manga)
}

/// What AniList added that's related to the user's anime and manga.
fn related(backend: &Backend) -> Vec<News> {
    let kept: Option<(i64, Vec<Addition>)> = backend.db.get_kv(RELATED);
    let viewer = backend.anilist.viewer().map(|viewer| viewer.id);
    let Some((_, additions)) = kept.filter(|(user, _)| Some(*user) == viewer) else {
        return Vec::new();
    };
    let language = backend.settings().ui.title_language;
    let oldest = unix_now() - MONTH;
    let news = |addition: Addition| {
        let media = addition.media.filter(|media| is_wanted(backend, media))?;
        let text = match media.kind() {
            MediaKind::Anime => "Related anime added to AniList",
            MediaKind::Manga => "Related manga added to AniList",
        };
        (addition.created_at > oldest).then(|| News {
            title: media.title(language).to_owned(),
            text: text.to_owned(),
            image: media.cover().to_owned(),
            at: addition.created_at,
            media: Some((media.kind(), media.id)),
            topic: Topic::Show,
        })
    };
    additions.into_iter().filter_map(news).collect()
}

fn look_for_additions(backend: &Backend) {
    let Some(viewer) = backend.anilist.viewer() else {
        return;
    };
    let additions = match backend.anilist.additions() {
        Ok(additions) => additions,
        Err(e) => return crate::log!("notifications: {e}"),
    };
    if let Err(e) = backend.db.set_kv(RELATED, &(viewer.id, additions)) {
        crate::log!("notifications: {e}");
    }
    backend.changed();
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
            let media = aired.media.filter(|media| is_wanted(backend, media))?;
            let entry = list.find(media.id).filter(|e| is_followed(e))?;
            (entry.progress < aired.episode).then(|| News {
                title: media.title(language).to_owned(),
                text: format!("Episode {} is out", aired.episode),
                image: media.cover().to_owned(),
                at: aired.airing_at,
                media: Some((MediaKind::Anime, media.id)),
                topic: Topic::Show,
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
        .filter(|e| e.status.is_watching() && is_wanted(backend, &e.media))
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
                topic: Topic::Show,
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
                image: entry.media.cover().to_owned(),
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
    backend.notifications.keep_said(news, unix_now());
    if backend.notifications.is_in_front.load(Ordering::Relaxed) {
        return;
    }
    let ask = backend.asker();
    let request = Request::Open(news.media.map(|(kind, id)| Wanted::Page(kind, id)));
    notice::show(&news.title, &news.text, move || ask(request));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_isnt_kept_twice_in_a_moment() {
        let news = |text: &str| News {
            text: text.to_owned(),
            topic: Topic::Error,
            ..News::default()
        };
        let mut log = Vec::new();
        assert!(add(&mut log, news("a"), 1000));
        assert!(add(&mut log, news("b"), 1001));
        assert!(!add(&mut log, news("a"), 1000 + SAME_WITHIN - 1));
        assert!(add(&mut log, news("a"), 1000 + SAME_WITHIN));
        let texts: Vec<_> = log
            .iter()
            .map(|news| (news.at, news.text.as_str()))
            .collect();
        assert_eq!(texts, [(1600, "a"), (1001, "b"), (1000, "a")]);
    }

    #[test]
    fn pages_hear_what_was_said_since() {
        let notifications = Notifications::default();
        let news = |text: &str| News {
            text: text.to_owned(),
            ..News::default()
        };
        notifications.keep_said(&news("a"), 1000);
        // In the same second it still comes after.
        notifications.keep_said(&news("b"), 1000);
        let texts = |number| -> Vec<String> {
            let said = notifications.said_after(number);
            said.into_iter().map(|(_, news)| news.text).collect()
        };
        assert_eq!(texts(0), ["a", "b"]);
        assert_eq!(texts(1000), ["b"]);
        assert!(texts(1001).is_empty());
        (0..50).for_each(|_| notifications.keep_said(&news("c"), 2000));
        assert_eq!(notifications.said_after(0).len(), MAX_SAID);
    }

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
