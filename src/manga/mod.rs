//! Reading manga: from extensions, or from chapters that were downloaded.

pub mod archive;
mod downloads;
mod library;
mod pairs;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rusqlite::params;
use serde::{Deserialize, Serialize};

pub use self::archive::picture_type;
pub use self::downloads::{Job, MangaDownloads, State, download, go_on};
pub use self::library::{Library, Series, Shelf, Volume, series_of};
pub use self::pairs::{PageLook, pair_up};
use crate::anilist::{ListEntry, Media, MediaId};
use crate::backend::Backend;
use crate::db::{Db, to_json};
use crate::extensions;
use crate::library::Host;
use crate::paths;
use crate::providers::{Chapter, ChapterPage, FoundManga, MangaProvider};
use crate::settings::MangaSettings;
use crate::share::SharedPage;
use crate::util::text::similarity;
use crate::util::{Error, Result, unix_now};

/// Stands in for a provider's id for chapters read from the folder.
pub const LOCAL: &str = "local";

const HOUR: Duration = Duration::from_secs(3600);
/// Sites' links to pages often stop working soon.
const KEEP_PAGES: Duration = Duration::from_secs(10 * 60);

/// A chapter's number, if it has one.
pub fn number(chapter: &str) -> Option<f64> {
    chapter.trim().parse().ok().filter(|n: &f64| n.is_finite())
}

pub fn library(settings: &MangaSettings) -> Library {
    let dir = match settings.dir.as_os_str().is_empty() {
        true => paths::home().join("Manga"),
        false => settings.dir.clone(),
    };
    Library { dir }
}

// --- where reading stopped -------------------------------------------------------

/// Where reading a manga stopped.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Position {
    pub provider: String,
    pub chapter_id: String,
    /// Its number.
    pub chapter: String,
    /// From 0.
    pub page: usize,
    /// How many the chapter has.
    pub pages: usize,
    pub updated_at: i64,
}

impl Position {
    /// Whether the chapter was read to its end.
    pub fn is_finished(&self) -> bool {
        self.pages > 0 && self.page + 1 >= self.pages
    }
}

fn position_key(id: MediaId) -> String {
    format!("manga-position:{id}")
}

pub fn position(db: &Db, id: MediaId) -> Option<Position> {
    db.get_kv(&position_key(id))
}

pub fn save_position(db: &Db, id: MediaId, position: Position) -> Result<()> {
    let position = Position {
        updated_at: unix_now(),
        ..position
    };
    db.set_kv(&position_key(id), &position)
}

// --- a provider's chapters --------------------------------------------------------

/// A provider's manga that a manga of AniList's is.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Match {
    pub id: String,
    pub title: String,
    /// How sure that is; 1 when it was chosen by hand.
    pub score: f64,
}

/// What a provider has of a manga.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Found {
    /// The provider's name for it, if it has it.
    #[serde(rename = "mapping")]
    pub matched: Option<Match>,
    pub chapters: Vec<Chapter>,
}

fn provider(backend: &Backend, id: &str) -> Result<Arc<dyn MangaProvider>> {
    let mut all = backend.extensions.manga_providers().into_iter();
    all.find(|p| p.id() == id)
        .ok_or_else(|| Error::new("Its extension isn't installed, or is turned off."))
}

pub fn chapters_key(provider: &str, id: MediaId) -> String {
    format!("manga-ch:{provider}:{id}")
}

fn saved_match(db: &Db, provider: &str, id: MediaId) -> Option<Match> {
    let saved: String = db
        .conn()
        .query_row(
            "SELECT value FROM stream_mappings WHERE provider = ?1 AND media_id = ?2 AND mode = ''",
            params![format!("manga:{provider}"), id],
            |row| row.get(0),
        )
        .ok()?;
    serde_json::from_str(&saved).ok()
}

/// Says which of a provider's manga this one is.
pub fn save_match(db: &Db, provider: &str, id: MediaId, found: &Match) -> Result<()> {
    db.conn().execute(
        "INSERT OR REPLACE INTO stream_mappings(provider, media_id, mode, value) VALUES(?1, ?2, '', ?3)",
        params![format!("manga:{provider}"), id, to_json(found)],
    )?;
    Ok(())
}

pub fn search(backend: &Backend, id: &str, text: &str) -> Result<Vec<FoundManga>> {
    provider(backend, id)?.search(text, 0)
}

/// The chapters a provider has of a manga, by number. As they were known
/// before when it can't be asked.
pub fn chapters(backend: &Backend, id: &str, media: &Media, refresh: bool) -> Result<Found> {
    let db = &backend.db;
    let key = chapters_key(id, media.id);
    if !refresh && let Some(known) = db.cached(&key) {
        return Ok(known);
    }
    let fetched = provider(backend, id).and_then(|p| fetch_chapters(db, &*p, media, refresh));
    match fetched {
        Ok(found) => {
            // An empty list is often only a site's bad moment.
            if !found.chapters.is_empty() {
                db.cache(&key, &found, HOUR);
            }
            Ok(found)
        }
        Err(e) => db.cached_stale(&key).ok_or(e),
    }
}

fn fetch_chapters(
    db: &Db,
    provider: &dyn MangaProvider,
    media: &Media,
    refresh: bool,
) -> Result<Found> {
    let saved = saved_match(db, provider.id(), media.id);
    let matched = match saved.filter(|m| !refresh || m.score >= 1.0) {
        Some(matched) => matched,
        None => {
            let Some(matched) = find_match(provider, media)? else {
                return Ok(Found::default());
            };
            save_match(db, provider.id(), media.id, &matched)?;
            matched
        }
    };
    let mut chapters = provider.chapters(&matched.id)?;
    let order = |c: &Chapter| number(&c.chapter).unwrap_or(0.0);
    chapters.sort_by(|a, b| {
        let by_number = order(a).total_cmp(&order(b));
        by_number.then(a.index.total_cmp(&b.index))
    });
    Ok(Found {
        matched: Some(matched),
        chapters,
    })
}

/// The provider's manga whose title is the most like one of this one's.
fn find_match(provider: &dyn MangaProvider, media: &Media) -> Result<Option<Match>> {
    const SURE: f64 = 0.9;
    let mut best: Option<Match> = None;
    let mut failed = None;
    let titles = [&media.title.english, &media.title.romaji];
    for title in titles.into_iter().filter(|t| !t.trim().is_empty()) {
        let found = match provider.search(title, media.year().unwrap_or(0)) {
            Ok(found) => found,
            Err(e) => {
                failed = Some(e);
                continue;
            }
        };
        for manga in found {
            let score = likeness(media, &manga);
            if best.as_ref().is_none_or(|best| score > best.score) {
                best = Some(Match {
                    id: manga.id,
                    title: manga.title,
                    score,
                });
            }
        }
        if best.as_ref().is_some_and(|best| best.score > SURE) {
            break;
        }
    }
    match (best, failed) {
        (None, Some(e)) => Err(e),
        (best, _) => Ok(best),
    }
}

fn likeness(media: &Media, found: &FoundManga) -> f64 {
    if found.search_rating > 0.0 {
        return found.search_rating;
    }
    let named = || std::iter::once(&found.title).chain(&found.synonyms);
    let titles = media.all_titles().into_iter();
    titles
        .flat_map(|title| named().map(move |other| similarity(title, other)))
        .fold(0.0, f64::max)
}

// --- where to go on -----------------------------------------------------------------

/// The provider a manga is read from: the one chosen for it, else the one
/// chosen for all, else the first there is.
pub fn provider_for(backend: &Backend, id: MediaId) -> Option<String> {
    let installed = backend.extensions.manga_providers();
    let is_installed = |id: &String| installed.iter().any(|p| p.id() == id);
    let chosen = backend.db.get_kv(&format!("manga-provider:{id}"));
    let usual = backend.settings().manga.default_provider.clone();
    chosen
        .filter(is_installed)
        .or_else(|| Some(usual).filter(is_installed))
        .or_else(|| installed.first().map(|p| p.id().to_owned()))
}

pub fn choose_provider(db: &Db, id: MediaId, provider: &str) -> Result<()> {
    db.set_kv(&format!("manga-provider:{id}"), provider)
}

/// A place in a list of chapters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Place {
    pub chapter: usize,
    pub page: usize,
}

/// Where to go on: where reading stopped, or the next chapter once that one
/// was read to its end, unless the list's progress is further.
pub fn go_on_at(
    chapters: &[Chapter],
    provider: &str,
    position: Option<&Position>,
    progress: i32,
) -> Option<Place> {
    let progress = f64::from(progress);
    let is_unread = |c: &Chapter| number(&c.chapter).is_none_or(|n| n > progress);
    let stopped = position.and_then(|position| {
        let is_it = |c: &Chapter| {
            // A chapter read from its file goes by its number elsewhere.
            let is_same_place = position.provider == provider;
            let by_number = [&*position.provider, provider].contains(&LOCAL)
                && !position.chapter.is_empty()
                && c.chapter == position.chapter;
            (is_same_place && c.id == position.chapter_id) || by_number
        };
        let at = chapters.iter().position(is_it)?;
        Some(match position.is_finished() {
            true => Place {
                chapter: at + 1,
                page: 0,
            },
            false => Place {
                chapter: at,
                page: position.page,
            },
        })
    });
    let stopped = stopped.filter(|at| chapters.get(at.chapter).is_some_and(is_unread));
    let is_next = |c: &Chapter| number(&c.chapter).is_some_and(|n| n > progress);
    let next = || chapters.iter().position(is_next).unwrap_or(0);
    let start = || Place {
        chapter: next(),
        page: 0,
    };
    (!chapters.is_empty()).then(|| stopped.unwrap_or_else(start))
}

/// What to open the reader with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    /// Where reading stopped.
    GoOn,
    /// A provider's chapter, by its id, where reading it stopped.
    Chapter { provider: String, id: String },
}

/// A manga that's being read: the chapters, and where to start.
#[derive(Debug, Clone, Default)]
pub struct Reading {
    pub provider: String,
    pub chapters: Vec<Chapter>,
    pub at: Place,
}

pub fn start_reading(backend: &Backend, id: MediaId, start: &Start) -> Result<Reading> {
    let provider = match start {
        Start::GoOn => provider_for(backend, id).unwrap_or_else(|| LOCAL.to_owned()),
        Start::Chapter { provider, .. } => provider.clone(),
    };
    let mut reading = Reading {
        provider,
        ..Reading::default()
    };
    if reading.provider != LOCAL {
        let media = backend.media(id)?;
        match chapters(backend, &reading.provider, &media, false) {
            Ok(found) => reading.chapters = found.chapters,
            Err(e) if *start != Start::GoOn => return Err(e),
            Err(e) => crate::log!("manga: {e}"),
        }
    }
    if reading.chapters.is_empty() {
        reading.provider = LOCAL.to_owned();
        reading.chapters = local_chapters(&volumes(backend, id));
    }
    let position = position(&backend.db, id);
    let nothing = || Error::new("There are no chapters to read.");
    reading.at = match start {
        Start::GoOn => {
            let progress = backend.anilist.entry(id).map_or(0, |e| e.progress);
            let (chapters, provider) = (&reading.chapters, &reading.provider);
            go_on_at(chapters, provider, position.as_ref(), progress).ok_or_else(nothing)?
        }
        Start::Chapter { provider, id } => {
            let chapter = reading.chapters.iter().position(|c| c.id == *id);
            let stopped = position.filter(|p| p.provider == *provider && p.chapter_id == *id);
            Place {
                chapter: chapter.ok_or_else(nothing)?,
                page: stopped.map_or(0, |p| p.page),
            }
        }
    };
    Ok(reading)
}

/// Every downloaded manga: those here, and those that only others have.
pub fn shelves(backend: &Backend) -> Result<Vec<Shelf>> {
    let mut shelves = library(&backend.settings().manga).shelves()?;
    for shelf in backend.sharing.manga_shelves(backend) {
        let is_it = |s: &Shelf| s.series.anilist_id == shelf.series.anilist_id;
        if !shelves.iter().any(is_it) {
            shelves.push(shelf);
        }
    }
    shelves.sort_by_key(|shelf| -shelf.updated);
    Ok(shelves)
}

/// A manga's downloaded chapters: those here, and those that only others
/// have.
pub fn volumes(backend: &Backend, id: MediaId) -> Vec<Volume> {
    let mut volumes = library(&backend.settings().manga).chapters(id);
    for volume in backend.sharing.manga_chapters(backend, id) {
        if !volumes
            .iter()
            .any(|v| v.is(&volume.chapter, &volume.provider))
        {
            volumes.push(volume);
        }
    }
    volumes.sort_by(|a, b| {
        let number = |v: &Volume| number(&v.chapter.chapter).unwrap_or(0.0);
        number(a).total_cmp(&number(b))
    });
    volumes
}

/// Downloaded chapters as if a provider listed them: by their files.
pub fn local_chapters(volumes: &[Volume]) -> Vec<Chapter> {
    let chapter = |volume: &Volume| Chapter {
        id: volume.path.to_string_lossy().into_owned(),
        ..volume.chapter.clone()
    };
    volumes.iter().map(chapter).collect()
}

// --- new chapters -------------------------------------------------------------------

/// A manga's last chapter, and when one after it was noticed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Noticed {
    latest: f64,
    /// The last one before that.
    since: f64,
    /// 0 when nothing new came yet.
    at: i64,
}

const NOTICED: &str = "manga-noticed";

/// How many chapters came of each manga being read that weren't read yet, and
/// when. What one has the first time it's looked at isn't new.
pub fn new_chapters(backend: &Backend, reading: &[&ListEntry]) -> HashMap<MediaId, (i32, i64)> {
    let db = &backend.db;
    let providers = backend.extensions.manga_providers();
    let providers: Vec<_> = providers.iter().map(|p| p.id().to_owned()).collect();
    let noticed: HashMap<MediaId, Noticed> = db.get_kv(NOTICED).unwrap_or_default();
    let mut now_noticed = HashMap::new();
    let mut new = HashMap::new();
    for entry in reading {
        let id = entry.media_id;
        let before = noticed.get(&id).copied();
        let Some(latest) = latest_chapter(db, &providers, id) else {
            now_noticed.extend(before.map(|b| (id, b)));
            continue;
        };
        let now = notice(before, latest, unix_now());
        now_noticed.insert(id, now);
        let count = count_new(now, entry.progress);
        if count > 0 {
            new.insert(id, (count, now.at));
        }
    }
    if now_noticed != noticed
        && let Err(e) = db.set_kv(NOTICED, &now_noticed)
    {
        crate::log!("manga: {e}");
    }
    new
}

fn notice(before: Option<Noticed>, latest: f64, now: i64) -> Noticed {
    match before {
        Some(before) if before.latest == latest => before,
        Some(before) => Noticed {
            latest,
            since: before.latest,
            // Another provider's shorter list: nothing came.
            at: if latest < before.latest { 0 } else { now },
        },
        None => Noticed {
            latest,
            ..Noticed::default()
        },
    }
}

fn count_new(noticed: Noticed, progress: i32) -> i32 {
    if noticed.at == 0 {
        return 0;
    }
    let latest = noticed.latest.floor() as i32;
    let came = latest - noticed.since.floor() as i32;
    (latest - progress).min(came).max(0)
}

/// The highest chapter known of a manga, in the lists looked up so far. None
/// for one never opened.
fn latest_chapter(db: &Db, providers: &[String], id: MediaId) -> Option<f64> {
    let known = providers
        .iter()
        .filter_map(|p| db.cached_stale::<Found>(&chapters_key(p, id)));
    known
        .flat_map(|found| found.chapters)
        .filter_map(|c| number(&c.chapter))
        .max_by(f64::total_cmp)
}

/// Looks up again the chapters of the manga that are being read, each at most
/// every six hours. Only of those opened before: none is matched to a
/// provider by itself. Says whether any was looked up.
pub fn look_for_new_chapters(backend: &Backend) -> bool {
    static IS_RUNNING: AtomicBool = AtomicBool::new(false);
    if IS_RUNNING.swap(true, Ordering::AcqRel) {
        return false;
    }
    let mut has_looked = false;
    let list = backend.anilist.manga_list();
    let reading = list.entries().iter().filter(|e| e.status.is_watching());
    let db = &backend.db;
    for entry in reading {
        for provider in backend.extensions.manga_providers() {
            let key = chapters_key(provider.id(), entry.media_id);
            let is_stale =
                db.cached::<Found>(&key).is_none() && db.cached_stale::<Found>(&key).is_some();
            let mark = format!("manga-recheck:{}:{}", provider.id(), entry.media_id);
            if !is_stale || db.cached::<bool>(&mark).is_some() {
                continue;
            }
            db.cache(&mark, &true, 6 * HOUR);
            if let Err(e) = chapters(backend, provider.id(), &entry.media, false) {
                crate::log!("manga: {e}");
            }
            has_looked = true;
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    IS_RUNNING.store(false, Ordering::Release);
    has_looked
}

// --- pages ----------------------------------------------------------------------------

/// Where a page's picture is.
#[derive(Debug, Clone, PartialEq)]
pub enum Page {
    Online(ChapterPage),
    /// The nth of a downloaded chapter.
    File(PathBuf, usize),
    /// One of a chapter that's on another computer.
    Shared(SharedPage),
}

impl Page {
    pub fn load(&self) -> Result<Vec<u8>> {
        match self {
            Self::Online(page) => extensions::picture(&page.url, &page.headers),
            Self::File(path, index) => archive::Archive::open(path)?.page(*index),
            Self::Shared(page) => page.load(),
        }
    }
}

/// A chapter's pages: from its file if it was downloaded, here or on another
/// computer, whatever provider it's listed by.
pub fn pages(
    backend: &Arc<Backend>,
    provider_id: &str,
    id: MediaId,
    chapter: &Chapter,
) -> Result<Vec<Page>> {
    if provider_id == LOCAL {
        return file_pages(backend, Path::new(&chapter.id));
    }
    if let Some(file) = library(&backend.settings().manga).chapter(id, provider_id, chapter) {
        return file_pages(backend, &file);
    }
    let shared = backend.sharing.manga_chapters(backend, id);
    if let Some(volume) = shared.iter().find(|v| v.is(chapter, provider_id)) {
        match file_pages(backend, &volume.path) {
            Ok(pages) => return Ok(pages),
            Err(e) => crate::log!("manga: {e}"),
        }
    }
    let online = online_pages(backend, provider_id, &chapter.id)?;
    Ok(online.into_iter().map(Page::Online).collect())
}

fn file_pages(backend: &Arc<Backend>, file: &Path) -> Result<Vec<Page>> {
    if Host::parse(file).is_some() {
        let pages = backend.sharing.manga_pages(backend, file)?;
        return with_pages(pages.into_iter().map(Page::Shared).collect());
    }
    let count = archive::Archive::open(file)?.page_count();
    with_pages((0..count).map(|n| Page::File(file.to_owned(), n)).collect())
}

fn with_pages(pages: Vec<Page>) -> Result<Vec<Page>> {
    if pages.is_empty() {
        let text =
            "This chapter's file has no pictures in it. Replace the file or read another chapter.";
        return Err(Error::new(text));
    }
    Ok(pages)
}

fn online_pages(backend: &Backend, provider_id: &str, chapter: &str) -> Result<Vec<ChapterPage>> {
    let key = format!("manga-pages:{provider_id}:{chapter}");
    if let Some(pages) = backend.db.cached(&key) {
        return Ok(pages);
    }
    let mut pages = provider(backend, provider_id)?.pages(chapter)?;
    if pages.is_empty() {
        return Err(Error::new("The site has no pages for this chapter."));
    }
    pages.sort_by(|a, b| a.index.total_cmp(&b.index));
    backend.db.cache(&key, &pages, KEEP_PAGES);
    Ok(pages)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anilist::Title;

    /// Has two manga, of which one has chapters.
    struct Site;

    impl MangaProvider for Site {
        fn id(&self) -> &str {
            "site"
        }

        fn name(&self) -> &str {
            "Site"
        }

        fn search(&self, text: &str, _: i32) -> Result<Vec<FoundManga>> {
            if text == "Offline" {
                return Err(Error::new("no answer"));
            }
            let manga = |id: &str, title: &str| FoundManga {
                id: id.into(),
                title: title.into(),
                ..FoundManga::default()
            };
            Ok(vec![
                manga("1", "Yotsuba Spin-off"),
                manga("2", "Yotsuba to!"),
            ])
        }

        fn chapters(&self, manga: &str) -> Result<Vec<Chapter>> {
            assert_eq!(manga, "2");
            let chapter = |number: &str, index| Chapter {
                chapter: number.into(),
                index,
                ..Chapter::default()
            };
            Ok(vec![
                chapter("10", 2.0),
                chapter("9.5", 1.0),
                chapter("2", 0.0),
            ])
        }

        fn pages(&self, _: &str) -> Result<Vec<ChapterPage>> {
            Ok(Vec::new())
        }
    }

    fn manga(romaji: &str) -> Media {
        Media {
            id: 5,
            title: Title {
                romaji: romaji.into(),
                ..Title::default()
            },
            ..Media::default()
        }
    }

    #[test]
    fn matches_by_title_and_sorts_by_number() {
        let db = Db::in_memory();
        let found = fetch_chapters(&db, &Site, &manga("Yotsuba to!"), false).unwrap();
        let numbers: Vec<_> = found.chapters.iter().map(|c| c.chapter.as_str()).collect();
        assert_eq!(numbers, ["2", "9.5", "10"]);
        let matched = saved_match(&db, "site", 5).unwrap();
        assert_eq!(
            (matched.id.as_str(), found.matched.clone()),
            ("2", Some(matched.clone()))
        );
        // Once matched it isn't searched for again.
        assert!(fetch_chapters(&db, &Site, &manga("Offline"), false).is_ok());
        assert!(fetch_chapters(&Db::in_memory(), &Site, &manga("Offline"), false).is_err());

        db.cache(&chapters_key("site", 5), &found, HOUR);
        let providers = ["site".to_owned(), "other".to_owned()];
        assert_eq!(latest_chapter(&db, &providers, 5), Some(10.0));
        assert_eq!(latest_chapter(&db, &providers, 6), None);
    }

    #[test]
    fn goes_on_where_reading_stopped() {
        let chapter = |number: &str| Chapter {
            id: format!("c{number}"),
            chapter: number.into(),
            ..Chapter::default()
        };
        let chapters = ["1", "2", "2.5", "3"].map(chapter);
        let at = |provider: &str, number: &str, page, pages| Position {
            provider: provider.into(),
            chapter_id: format!("c{number}"),
            chapter: number.into(),
            page,
            pages,
            updated_at: 0,
        };
        let place = |position: Option<Position>, progress| {
            let at = go_on_at(&chapters, "site", position.as_ref(), progress).unwrap();
            (at.chapter, at.page)
        };
        assert_eq!(place(None, 0), (0, 0));
        assert_eq!(place(None, 2), (2, 0));
        assert_eq!(place(None, 9), (0, 0));
        assert_eq!(place(Some(at("site", "2", 4, 20)), 1), (1, 4));
        assert_eq!(place(Some(at("site", "2", 19, 20)), 1), (2, 0));
        // The list is further, or it was read somewhere else.
        assert_eq!(place(Some(at("site", "2", 4, 20)), 2), (2, 0));
        assert_eq!(place(Some(at("other", "2", 4, 20)), 1), (1, 0));
        assert_eq!(place(Some(at(LOCAL, "2", 4, 20)), 1), (1, 4));
        assert_eq!(go_on_at(&[], "site", None, 0), None);
    }

    #[test]
    fn only_what_comes_later_is_new() {
        let first = notice(None, 100.0, 50);
        assert_eq!(count_new(first, 10), 0);
        let later = notice(Some(first), 102.5, 60);
        assert_eq!((count_new(later, 10), later.at), (2, 60));
        assert_eq!(count_new(later, 101), 1);
        assert_eq!(count_new(later, 102), 0);
        assert_eq!(notice(Some(later), 102.5, 70), later);
        assert_eq!(count_new(notice(Some(later), 90.0, 80), 10), 0);
    }

    #[test]
    fn remembers_where_reading_stopped() {
        let db = Db::in_memory();
        assert_eq!(position(&db, 5), None);
        let at = Position {
            chapter: "3".into(),
            page: 8,
            pages: 10,
            ..Position::default()
        };
        save_position(&db, 5, at.clone()).unwrap();
        assert!(!position(&db, 5).unwrap().is_finished());
        save_position(&db, 5, Position { page: 9, ..at }).unwrap();
        assert!(position(&db, 5).unwrap().is_finished());
    }
}
