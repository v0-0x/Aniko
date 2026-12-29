//! Downloads chapters into the manga folder, one after the other so that a
//! site isn't asked for too much at once. What still waits when the app ends
//! goes on the next time, a chapter that was cut off with the pages it has.

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::archive::Writer;
use super::library::{Series, chapter_name, cover_file};
use super::{Library, archive, library, number, online_pages};
use crate::anilist::MediaId;
use crate::backend::Backend;
use crate::db::Db;
use crate::extensions;
use crate::providers::{Chapter, ChapterPage};
use crate::util::{Error, Result, checksum, files, http};

/// How long there may be no internet before a chapter fails.
const OFFLINE_FOR: Duration = Duration::from_secs(24 * 3600);
/// How often it's looked whether it's back.
const LOOK_EVERY: Duration = Duration::from_secs(30);

/// Where the database has the list.
const LIST: &str = "manga:downloads";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub enum State {
    #[default]
    Waiting,
    #[serde(skip)]
    Loading {
        page: usize,
        of: usize,
    },
    Failed(String),
}

/// A chapter to download. It's gone from the list once it's there.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Job {
    number: u64,
    pub media_id: MediaId,
    pub provider: String,
    pub chapter: Chapter,
    pub state: State,
    /// The folder with the pages that are here.
    pages: PathBuf,
}

impl Job {
    pub fn is_active(&self) -> bool {
        !matches!(self.state, State::Failed(_))
    }

    pub fn is(&self, id: MediaId, provider: &str, chapter: &Chapter) -> bool {
        let is_same = match chapter.chapter.as_str() {
            "" => self.provider == provider && self.chapter.id == chapter.id,
            number => self.chapter.chapter == number,
        };
        self.media_id == id && is_same
    }
}

#[derive(Default)]
struct Queue {
    jobs: Vec<Job>,
    next_number: u64,
    is_running: bool,
}

impl Queue {
    fn get(&mut self, number: u64) -> Option<&mut Job> {
        self.jobs.iter_mut().find(|job| job.number == number)
    }
}

pub struct MangaDownloads {
    db: Arc<Db>,
    queue: Mutex<Queue>,
}

impl MangaDownloads {
    /// With what was left the last time.
    pub fn new(db: Arc<Db>) -> Self {
        let jobs: Vec<Job> = db.get_kv(LIST).unwrap_or_default();
        let next_number = jobs.iter().map(|job| job.number).max().unwrap_or(0);
        let queue = Queue {
            jobs,
            next_number,
            is_running: false,
        };
        Self {
            db,
            queue: Mutex::new(queue),
        }
    }

    fn save(&self, queue: &Queue) {
        let mut jobs = queue.jobs.clone();
        for job in jobs.iter_mut().filter(|job| job.is_active()) {
            job.state = State::Waiting;
        }
        if let Err(e) = self.db.set_kv(LIST, &jobs) {
            crate::log!("manga downloads: {e}");
        }
    }

    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// In the order they were asked for.
    pub fn jobs(&self) -> Vec<Job> {
        self.queue().jobs.clone()
    }

    pub fn active_count(&self) -> usize {
        self.queue()
            .jobs
            .iter()
            .filter(|job| job.is_active())
            .count()
    }

    /// Cancels a download, or forgets one that failed.
    pub fn remove(&self, job: &Job) {
        let mut queue = self.queue();
        let is_loading = |j: &Job| matches!(j.state, State::Loading { .. });
        // Who downloads it deletes its pages then.
        if let Some(job) = queue.get(job.number).filter(|job| !is_loading(job)) {
            delete_pages(&job.pages);
        }
        queue.jobs.retain(|j| j.number != job.number);
        self.save(&queue);
    }

    /// Queues chapters, but for those that wait already. Says how many.
    fn add(&self, id: MediaId, provider: &str, chapters: Vec<Chapter>) -> usize {
        let mut queue = self.queue();
        let mut added = 0;
        for chapter in chapters {
            let failed = |job: &Job| !job.is_active() && job.is(id, provider, &chapter);
            let pages = queue.jobs.iter().find(|job| failed(job));
            // It goes on if it's from the same place.
            let pages = pages.map(|job| job.pages.clone()).unwrap_or_default();
            queue.jobs.retain(|job| !failed(job));
            let is_waiting = queue.jobs.iter().any(|job| job.is(id, provider, &chapter));
            if is_waiting || !is_named_safely(&chapter) {
                continue;
            }
            queue.next_number += 1;
            let job = Job {
                number: queue.next_number,
                media_id: id,
                provider: provider.to_owned(),
                chapter,
                state: State::Waiting,
                pages,
            };
            queue.jobs.push(job);
            added += 1;
        }
        self.save(&queue);
        added
    }

    /// The next that waits. Without one, what works the queue off ends.
    fn next(&self) -> Option<Job> {
        let mut queue = self.queue();
        let next = queue.jobs.iter_mut().find(|j| j.state == State::Waiting);
        let next = next.map(|job| {
            job.state = State::Loading { page: 0, of: 0 };
            job.clone()
        });
        queue.is_running = next.is_some();
        next
    }

    /// Notes how far a download is. Fails once it was canceled.
    fn progress(&self, job: &Job, page: usize, of: usize) -> Result<()> {
        let mut queue = self.queue();
        let job = queue
            .get(job.number)
            .ok_or_else(|| Error::new("canceled"))?;
        job.state = State::Loading { page, of };
        Ok(())
    }

    /// Notes where a download's pages are. Fails once it was canceled.
    fn keep_pages_in(&self, job: &Job, folder: &Path) -> Result<()> {
        let mut queue = self.queue();
        let job = queue
            .get(job.number)
            .ok_or_else(|| Error::new("canceled"))?;
        let before = std::mem::replace(&mut job.pages, folder.to_owned());
        if before != folder {
            // It was from another place, or its anime's folder has moved.
            delete_pages(&before);
        }
        self.save(&queue);
        Ok(())
    }

    fn is_wanted(&self, job: &Job) -> bool {
        self.queue().get(job.number).is_some()
    }

    fn end(&self, job: &Job, result: Result<()>) {
        let mut queue = self.queue();
        match (result, queue.get(job.number)) {
            (Err(e), Some(job)) => job.state = State::Failed(e.0),
            _ => queue.jobs.retain(|j| j.number != job.number),
        }
        self.save(&queue);
    }
}

/// No more chapters are taken in at once: a site could list any number.
const MOST_AT_ONCE: usize = 2000;

/// The number is part of the file's name, and comes from the site.
fn is_named_safely(chapter: &Chapter) -> bool {
    let text = &chapter.chapter;
    let is_plain = text.chars().all(|c| c.is_ascii_digit() || c == '.');
    !chapter.id.is_empty() && (text.is_empty() || (is_plain && number(text).is_some()))
}

/// Downloads chapters that aren't here yet, in the background. Says how many.
pub fn download(
    backend: &Arc<Backend>,
    id: MediaId,
    provider: &str,
    mut chapters: Vec<Chapter>,
) -> usize {
    let here = library(&backend.settings().manga).chapters(id);
    chapters.retain(|chapter| !here.iter().any(|volume| volume.is(chapter, provider)));
    chapters.truncate(MOST_AT_ONCE);
    let downloads = &backend.manga_downloads;
    let added = downloads.add(id, provider, chapters);
    go_on(backend);
    backend.redraw();
    added
}

/// Downloads what waits, in the background.
pub fn go_on(backend: &Arc<Backend>) {
    let is_running = std::mem::replace(&mut backend.manga_downloads.queue().is_running, true);
    if !is_running {
        // It may take long, and mustn't keep Sabiko from ending.
        let backend = Arc::downgrade(backend);
        thread::spawn(move || {
            while let Some(backend) = backend.upgrade()
                && let Some(job) = backend.manga_downloads.next()
            {
                let result = save_when_online(&backend, &job);
                backend.manga_downloads.end(&job, result);
                backend.changed();
            }
        });
    }
}

/// Saves a chapter, and waits for the internet when that's gone.
fn save_when_online(backend: &Backend, job: &Job) -> Result<()> {
    let started = Instant::now();
    loop {
        let result = save_chapter(backend, job);
        let is_wanted = || backend.manga_downloads.is_wanted(job);
        if result.is_ok() || !is_wanted() || http::is_online() {
            return result;
        }
        if started.elapsed() > OFFLINE_FOR {
            return Err(Error::new("There was no internet for a day."));
        }
        let looked = Instant::now();
        while looked.elapsed() < LOOK_EVERY && is_wanted() {
            thread::sleep(Duration::from_millis(500));
        }
    }
}

fn save_chapter(backend: &Backend, job: &Job) -> Result<()> {
    let media = backend.anilist.details(job.media_id, false)?;
    let series = Series::new(&media, &job.provider);
    let pages = online_pages(backend, &job.provider, &job.chapter.id)?;
    let library: Library = library(&backend.settings().manga);
    let folder = library.prepare(&series)?;
    save_cover(&folder, &series);

    let path = folder.join(chapter_name(&folder, &job.provider, &job.chapter));
    // Only whole chapters have the name of one.
    let partial = path.with_extension("cbz.part");
    let kept = Kept::open(backend, job, &folder, pages.len())?;
    let saved = kept.fetch(backend, job, &pages).and_then(|()| {
        kept.write(job, &series, &partial)?;
        Ok(fs::rename(&partial, &path)?)
    });
    if saved.is_err() {
        let _ = fs::remove_file(&partial);
    }
    if saved.is_ok() || !backend.manga_downloads.is_wanted(job) {
        delete_pages(&kept.folder);
    }
    saved
}

/// The start of the names of folders with a chapter's pages. What else there
/// is of it tells the chapters apart.
const PAGES: &str = ".sabiko-chapter-";

/// The pages of a chapter that are here, each in a file of its own.
struct Kept {
    folder: PathBuf,
    count: usize,
}

impl Kept {
    fn open(backend: &Backend, job: &Job, folder: &Path, count: usize) -> Result<Self> {
        // With another number of pages, they're others.
        let what = format!("{}\0{}\0{count}", job.provider, job.chapter.id);
        let folder = folder.join(format!("{PAGES}{}", &checksum::of(what.as_bytes())[..16]));
        backend.manga_downloads.keep_pages_in(job, &folder)?;
        fs::create_dir_all(&folder)?;
        files::hide(&folder);
        Ok(Self { folder, count })
    }

    fn page(&self, index: usize) -> PathBuf {
        self.folder.join(index.to_string())
    }

    fn fetch(&self, backend: &Backend, job: &Job, pages: &[ChapterPage]) -> Result<()> {
        for (index, page) in pages.iter().enumerate() {
            let place = self.page(index);
            if place.is_file() {
                continue;
            }
            backend.manga_downloads.progress(job, index, self.count)?;
            backend.redraw();
            let failed = |e: Error| Error(format!("page {}: {e}", index + 1));
            let bytes = get_page(page).map_err(failed)?;
            if archive::picture_type(&bytes).is_none() {
                return Err(failed(Error::new("the site sent no picture")));
            }
            let new = place.with_extension("new");
            let mut file = fs::File::create(&new)?;
            file.write_all(&bytes)?;
            file.sync_data()?;
            fs::rename(new, place)?;
        }
        Ok(())
    }

    fn write(&self, job: &Job, series: &Series, path: &Path) -> Result<()> {
        let mut writer = Writer::create(path, self.count)?;
        for index in 0..self.count {
            writer.add_page(&fs::read(self.page(index))?)?;
        }
        writer.finish(series, &job.chapter, &job.provider)
    }
}

/// Deletes a folder of a chapter's pages, if that's what it is.
fn delete_pages(folder: &Path) {
    let name = folder.file_name().unwrap_or_default().to_string_lossy();
    if name.starts_with(PAGES)
        && let Err(e) = fs::remove_dir_all(folder)
        && e.kind() != ErrorKind::NotFound
    {
        crate::log!("{}: {e}", folder.display());
    }
}

fn save_cover(folder: &Path, series: &Series) {
    let path = cover_file(folder);
    if path.exists() || series.cover_url.is_empty() {
        return;
    }
    let saved = http::get_bytes(&series.cover_url).and_then(|bytes| Ok(fs::write(path, bytes)?));
    if let Err(e) = saved {
        crate::log!("manga cover: {e}");
    }
}

/// Asks a few times: sites fail now and then.
fn get_page(page: &ChapterPage) -> Result<Vec<u8>> {
    const PAUSES: [u64; 2] = [2, 4];
    for pause in PAUSES {
        match extensions::picture(&page.url, &page.headers) {
            Ok(bytes) => return Ok(bytes),
            Err(_) => thread::sleep(Duration::from_secs(pause)),
        }
    }
    extensions::picture(&page.url, &page.headers)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chapter(id: &str, number: &str) -> Chapter {
        Chapter {
            id: id.into(),
            chapter: number.into(),
            ..Chapter::default()
        }
    }

    #[test]
    fn queues_each_chapter_once() {
        let downloads = MangaDownloads::new(Arc::new(Db::in_memory()));
        let chapters = vec![
            chapter("a", "1"),
            chapter("b", "1"),
            chapter("c", "../1"),
            chapter("d", ""),
            chapter("e", ""),
        ];
        assert_eq!(downloads.add(5, "site", chapters), 3);
        assert_eq!(downloads.add(5, "other", vec![chapter("x", "1")]), 0);
        assert_eq!(downloads.add(6, "site", vec![chapter("a", "1")]), 1);

        let job = downloads.next().unwrap();
        assert_eq!(job.chapter.id, "a");
        downloads.progress(&job, 1, 2).unwrap();
        downloads.end(&job, Err(Error::new("no answer")));
        assert_eq!(downloads.active_count(), 3);
        // One that failed is tried again when it's asked for again.
        assert_eq!(downloads.add(5, "site", vec![chapter("a", "1")]), 1);
        assert_eq!(downloads.jobs().len(), 4);
    }

    #[test]
    fn canceling_ends_a_download() {
        let downloads = MangaDownloads::new(Arc::new(Db::in_memory()));
        downloads.add(5, "site", vec![chapter("a", "1")]);
        let job = downloads.next().unwrap();
        downloads.remove(&job);
        assert!(downloads.progress(&job, 1, 2).is_err());
        downloads.end(&job, Err(Error::new("canceled")));
        assert!(downloads.jobs().is_empty() && downloads.next().is_none());
    }

    #[test]
    fn goes_on_the_next_time() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::in_memory());
        let downloads = MangaDownloads::new(Arc::clone(&db));
        downloads.add(5, "site", vec![chapter("a", "1"), chapter("b", "2")]);
        let job = downloads.next().unwrap();
        let pages = dir.path().join(format!("{PAGES}1"));
        fs::create_dir(&pages).unwrap();
        downloads.keep_pages_in(&job, &pages).unwrap();
        downloads.progress(&job, 1, 2).unwrap();

        let downloads = MangaDownloads::new(Arc::clone(&db));
        let job = downloads.next().unwrap();
        assert_eq!((job.chapter.id.as_str(), &job.pages), ("a", &pages));
        // One that failed keeps its pages for when it's asked for again.
        downloads.end(&job, Err(Error::new("no answer")));
        assert_eq!(MangaDownloads::new(db).active_count(), 1);
        downloads.add(5, "site", vec![chapter("a", "1")]);
        let again = downloads.jobs().pop().unwrap();
        assert_eq!(again.pages, pages);
        downloads.remove(&again);
        assert!(!pages.exists());
        delete_pages(dir.path());
        assert!(dir.path().is_dir());
    }
}
