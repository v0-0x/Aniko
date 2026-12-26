//! Downloads chapters into the manga folder, one after the other so that a
//! site isn't asked for too much at once. What still waits is forgotten when
//! the app ends; what's done is in the folder.

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use super::archive::Writer;
use super::library::{Series, chapter_name, cover_file};
use super::{Library, library, number, online_pages};
use crate::anilist::MediaId;
use crate::backend::Backend;
use crate::extensions;
use crate::providers::{Chapter, ChapterPage};
use crate::util::{Error, Result, http};

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Waiting,
    Loading { page: usize, of: usize },
    Failed(String),
}

/// A chapter to download. It's gone from the list once it's there.
#[derive(Debug, Clone)]
pub struct Job {
    number: u64,
    pub media_id: MediaId,
    pub provider: String,
    pub chapter: Chapter,
    pub state: State,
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

#[derive(Default)]
pub struct MangaDownloads {
    queue: Mutex<Queue>,
}

impl MangaDownloads {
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
        self.queue().jobs.retain(|j| j.number != job.number);
    }

    /// Queues chapters, but for those that wait already. Says how many.
    fn add(&self, id: MediaId, provider: &str, chapters: Vec<Chapter>) -> usize {
        let mut queue = self.queue();
        let mut added = 0;
        for chapter in chapters {
            queue
                .jobs
                .retain(|job| job.is_active() || !job.is(id, provider, &chapter));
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
            };
            queue.jobs.push(job);
            added += 1;
        }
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

    fn end(&self, job: &Job, result: Result<()>) {
        let mut queue = self.queue();
        match (result, queue.get(job.number)) {
            (Err(e), Some(job)) => job.state = State::Failed(e.0),
            _ => queue.jobs.retain(|j| j.number != job.number),
        }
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
    let is_running = std::mem::replace(&mut downloads.queue().is_running, true);
    if !is_running {
        let backend = Arc::clone(backend);
        thread::spawn(move || work_off(&backend));
    }
    backend.redraw();
    added
}

fn work_off(backend: &Arc<Backend>) {
    while let Some(job) = backend.manga_downloads.next() {
        let result = save_chapter(backend, &job);
        backend.manga_downloads.end(&job, result);
        backend.changed();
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
    let saved = write_pages(backend, job, &series, &partial, &pages);
    let saved = saved.and_then(|()| Ok(fs::rename(&partial, &path)?));
    if saved.is_err() {
        let _ = fs::remove_file(&partial);
    }
    saved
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

fn write_pages(
    backend: &Backend,
    job: &Job,
    series: &Series,
    path: &Path,
    pages: &[ChapterPage],
) -> Result<()> {
    let mut writer = Writer::create(path, pages.len())?;
    for (index, page) in pages.iter().enumerate() {
        backend.manga_downloads.progress(job, index, pages.len())?;
        backend.redraw();
        let failed = |e| Error(format!("page {}: {e}", index + 1));
        let bytes = get_page(page).map_err(failed)?;
        writer.add_page(&bytes).map_err(failed)?;
    }
    writer.finish(series, &job.chapter, &job.provider)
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
        let downloads = MangaDownloads::default();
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
        let downloads = MangaDownloads::default();
        downloads.add(5, "site", vec![chapter("a", "1")]);
        let job = downloads.next().unwrap();
        downloads.remove(&job);
        assert!(downloads.progress(&job, 1, 2).is_err());
        downloads.end(&job, Err(Error::new("canceled")));
        assert!(downloads.jobs().is_empty() && downloads.next().is_none());
    }
}
