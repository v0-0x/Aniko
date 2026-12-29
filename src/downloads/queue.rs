//! What's to be downloaded and what was, kept in the database.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};

use super::parts;
use crate::anilist::MediaId;
use crate::db::{Db, to_json};
use crate::desktop::Window;
use crate::library::Moves;
use crate::settings::StreamMode;
use crate::util::{Error, Result};

/// What an attempt that was stopped ends with.
pub(super) const CANCELED: &str = "Canceled";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Queued,
    /// Looking for the stream.
    Resolving,
    Downloading,
    /// By the user, until they have it go on.
    Paused,
    Completed,
    Failed,
    Canceled,
}

impl Status {
    pub fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Resolving | Self::Downloading)
    }

    /// Whether there's nothing more to come of it by itself or the user.
    pub fn is_finished(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Canceled)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Download {
    pub id: String,
    pub media_id: MediaId,
    pub episode: i32,
    /// The anime's.
    pub title: String,
    pub image: String,
    pub mode: StreamMode,
    pub provider: String,
    pub quality: String,
    pub status: Status,
    /// 0 to 1.
    pub progress: f32,
    pub speed: String,
    /// How long it still takes.
    pub left: String,
    /// How much of the video there is, when it isn't known how long it is.
    pub so_far: String,
    /// Why it failed, or what one that's queued waits for.
    pub error: String,
    /// The file it was saved as.
    pub path: PathBuf,
    /// The folder with what's there of it until then.
    pub parts: PathBuf,
    /// In milliseconds since 1970.
    pub created_at: i64,
}

impl Download {
    /// Forgets how it went, but not how far it got.
    fn reset(&mut self, status: Status) {
        self.status = status;
        self.clear_pace();
        self.error.clear();
    }

    /// Gives up what's there of it, and says where that is.
    fn give_up_parts(&mut self) -> PathBuf {
        self.progress = 0.0;
        std::mem::take(&mut self.parts)
    }

    pub(super) fn clear_pace(&mut self) {
        self.speed.clear();
        self.left.clear();
        self.so_far.clear();
    }
}

/// An attempt at a download. It goes on for a moment after being canceled or
/// paused, and changes nothing any more then.
pub struct Run {
    /// As it was at the start.
    pub download: Download,
    is_stopped: Arc<AtomicBool>,
}

/// What came of an attempt.
pub(super) enum Outcome {
    Saved(PathBuf),
    /// It's for the user to do something about it.
    Failed(Error),
    /// It may work later: nothing's wrong but the connection.
    Broke(Error),
    /// There's no internet to download from.
    Offline,
}

/// How long there may be no internet before a download fails.
const OFFLINE_FOR: Duration = Duration::from_secs(24 * 3600);
/// How often it's looked whether it's back.
const LOOK_EVERY: Duration = Duration::from_secs(30);
/// How long to wait before each new attempt after the connection broke, until
/// it's enough. They're counted anew when one gets further than those before.
const PAUSES: [Duration; 5] = [
    Duration::from_secs(5),
    Duration::from_secs(20),
    Duration::from_secs(60),
    Duration::from_secs(5 * 60),
    Duration::from_secs(15 * 60),
];

/// A download that's put off after it broke, or was.
struct Wait {
    id: String,
    until: Instant,
    /// How often in a row it broke, and how far it had got.
    breaks: usize,
    progress: f32,
    offline_since: Option<Instant>,
}

/// An attempt that hasn't ended.
struct Attempt {
    id: String,
    is_stopped: Arc<AtomicBool>,
    /// What to delete once it has ended, and doesn't write there any more.
    leftover: PathBuf,
    /// How far the download is by the database.
    saved: f32,
}

impl Run {
    pub fn is_stopped(&self) -> bool {
        self.is_stopped.load(Ordering::Acquire)
    }
}

#[derive(Default)]
struct State {
    /// Oldest first.
    downloads: Vec<Download>,
    attempts: Vec<Attempt>,
    waits: Vec<Wait>,
    is_closing: bool,
}

impl State {
    fn get(&mut self, id: &str) -> Option<&mut Download> {
        self.downloads.iter_mut().find(|d| d.id == id)
    }

    fn is_running(&self, id: &str) -> bool {
        self.attempts.iter().any(|attempt| attempt.id == id)
    }

    /// When a queued download may start, if that isn't now.
    fn waits_until(&self, id: &str) -> Option<Instant> {
        let wait = self.waits.iter().find(|wait| wait.id == id)?;
        Some(wait.until).filter(|until| *until > Instant::now())
    }

    /// Has a download's attempt end, if there is one.
    fn stop(&mut self, id: &str) {
        self.waits.retain(|wait| wait.id != id);
        for attempt in self.attempts.iter().filter(|attempt| attempt.id == id) {
            attempt.is_stopped.store(true, Ordering::Release);
        }
    }

    /// The same, and deletes what's there of it: now, or when it has ended.
    fn abandon(&mut self, id: &str, parts: PathBuf) {
        self.stop(id);
        match self.attempts.iter_mut().find(|attempt| attempt.id == id) {
            Some(attempt) => attempt.leftover = parts,
            None => parts::delete(&parts),
        }
    }

    /// Puts off a download that broke. `None` when it was too often, or for
    /// too long.
    fn put_off(&mut self, id: &str, progress: f32, is_offline: bool) -> Option<()> {
        let now = Instant::now();
        let last = self.waits.iter().position(|wait| wait.id == id);
        let last = last.map(|index| self.waits.swap_remove(index));
        let mut wait = last.unwrap_or(Wait {
            id: id.to_owned(),
            until: now,
            breaks: 0,
            progress,
            offline_since: None,
        });
        if is_offline {
            let since = *wait.offline_since.get_or_insert(now);
            wait.until = now + LOOK_EVERY;
            if now - since > OFFLINE_FOR {
                return None;
            }
        } else {
            if progress > wait.progress + 0.01 {
                wait.breaks = 0;
                wait.progress = progress;
            }
            wait.offline_since = None;
            wait.until = now + *PAUSES.get(wait.breaks)?;
            wait.breaks += 1;
        }
        self.waits.push(wait);
        Some(())
    }
}

pub struct Downloads {
    db: Arc<Db>,
    window: Window,
    state: Mutex<State>,
    changed: Condvar,
}

impl Downloads {
    /// Those that the app's end interrupted go on.
    pub fn new(db: Arc<Db>, window: Window) -> Self {
        let mut downloads = load(&db).unwrap_or_else(|e| {
            crate::log!("downloads: {e}");
            Vec::new()
        });
        for download in downloads.iter_mut().filter(|d| d.status.is_active()) {
            download.reset(Status::Queued);
        }
        Self {
            db,
            window,
            state: Mutex::new(State {
                downloads,
                ..State::default()
            }),
            changed: Condvar::new(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Newest first.
    pub fn all(&self) -> Vec<Download> {
        self.state().downloads.iter().rev().cloned().collect()
    }

    pub fn active_count(&self) -> usize {
        let state = self.state();
        state
            .downloads
            .iter()
            .filter(|d| d.status.is_active())
            .count()
    }

    /// Queues one, unless it's being downloaded already.
    pub fn add(&self, mut download: Download) -> Result<()> {
        let mut state = self.state();
        let is_same = |d: &Download| {
            (d.media_id, d.episode, d.mode) == (download.media_id, download.episode, download.mode)
        };
        let same = state.downloads.iter_mut().find(|d| {
            let is_coming = !d.status.is_finished();
            is_coming && is_same(d)
        });
        if let Some(same) = same {
            if same.status == Status::Paused {
                same.reset(Status::Queued);
                self.keep(same);
                self.announce();
            }
            return Ok(());
        }
        let last = state.downloads.last().map_or(0, |d| d.created_at);
        // One a millisecond at most: it's what tells them apart.
        download.created_at = Utc::now().timestamp_millis().max(last + 1);
        download.id = format!("{:x}", download.created_at);
        self.save(&download)?;
        state.downloads.push(download);
        self.announce();
        Ok(())
    }

    pub fn cancel(&self, id: &str) {
        let mut state = self.state();
        if let Some(download) = state.get(id).filter(|d| !d.status.is_finished()) {
            let parts = download.give_up_parts();
            download.reset(Status::Canceled);
            self.keep(download);
            state.abandon(id, parts);
        }
        self.announce();
    }

    /// Stops one until it's to go on, from where it is.
    pub fn pause(&self, id: &str) {
        let mut state = self.state();
        if let Some(download) = state.get(id).filter(|d| d.status.is_active()) {
            download.reset(Status::Paused);
            self.keep(download);
            state.stop(id);
        }
        self.announce();
    }

    /// Has one that was paused, canceled or failed go on, as far as there's
    /// something left of it.
    pub fn retry(&self, id: &str) {
        let mut state = self.state();
        if let Some(download) = state.get(id).filter(|d| !d.status.is_active()) {
            download.reset(Status::Queued);
            self.keep(download);
            state.waits.retain(|wait| wait.id != id);
        }
        self.announce();
    }

    /// Takes one off the list. What was downloaded stays.
    pub fn remove(&self, id: &str) {
        self.remove_if(|d| d.id == id);
    }

    pub fn clear_finished(&self) {
        self.remove_if(|d| d.status.is_finished());
    }

    fn remove_if(&self, is_unwanted: impl Fn(&Download) -> bool) {
        let mut state = self.state();
        let all = std::mem::take(&mut state.downloads);
        let (unwanted, kept) = all.into_iter().partition(is_unwanted);
        state.downloads = kept;
        for Download { id, parts, .. } in unwanted {
            state.abandon(&id, parts);
            let conn = self.db.conn();
            if let Err(e) = conn.execute("DELETE FROM downloads WHERE id = ?1", [&id]) {
                crate::log!("downloads: {e}");
            }
        }
        self.announce();
    }

    /// Has those that are done know where their files are now, and the others
    /// what's there of them.
    pub fn follow(&self, moves: &Moves) {
        for download in &mut self.state().downloads {
            let (path, parts) = (moves.of(&download.path), moves.along(&download.parts));
            if path.is_some() || parts.is_some() {
                download.path = path.unwrap_or_else(|| std::mem::take(&mut download.path));
                download.parts = parts.unwrap_or_else(|| std::mem::take(&mut download.parts));
                self.keep(download);
            }
        }
    }

    /// Waits for something to download. `None` once the app closes.
    pub(super) fn next(&self) -> Option<Run> {
        let mut state = self.state();
        loop {
            if state.is_closing {
                return None;
            }
            // One that's queued again waits for its last attempt to end.
            let queued = state.downloads.iter();
            let mut queued =
                queued.filter(|d| d.status == Status::Queued && !state.is_running(&d.id));
            let next = queued.clone().find(|d| state.waits_until(&d.id).is_none());
            if let Some(download) = next.cloned() {
                let is_stopped = Arc::new(AtomicBool::new(false));
                state.attempts.push(Attempt {
                    id: download.id.clone(),
                    is_stopped: Arc::clone(&is_stopped),
                    leftover: PathBuf::new(),
                    saved: download.progress,
                });
                return Some(Run {
                    download,
                    is_stopped,
                });
            }
            let soonest = queued.by_ref().filter_map(|d| state.waits_until(&d.id));
            let soonest = soonest.min();
            state = match soonest {
                Some(at) => {
                    let left = at.saturating_duration_since(Instant::now());
                    let waited = self.changed.wait_timeout(state, left);
                    waited.unwrap_or_else(PoisonError::into_inner).0
                }
                None => {
                    let waited = self.changed.wait(state);
                    waited.unwrap_or_else(PoisonError::into_inner)
                }
            };
        }
    }

    /// Changes what an attempt's download is up to. How far it is is kept now
    /// and then, for the next time.
    pub(super) fn update(&self, run: &Run, change: impl FnOnce(&mut Download)) {
        let mut state = self.state();
        let State {
            downloads,
            attempts,
            ..
        } = &mut *state;
        let id = &run.download.id;
        let download = downloads.iter_mut().find(|d| d.id == *id);
        let attempt = attempts.iter_mut().find(|attempt| attempt.id == *id);
        if !run.is_stopped()
            && let (Some(download), Some(attempt)) = (download, attempt)
        {
            change(download);
            if (download.progress - attempt.saved).abs() >= 0.01 {
                attempt.saved = download.progress;
                self.keep(download);
            }
            self.window.redraw();
        }
    }

    /// Notes where an attempt keeps what it has. Fails once it's to end.
    pub(super) fn keep_parts_in(&self, run: &Run, dir: &Path) -> Result<()> {
        let mut state = self.state();
        let download = state.get(&run.download.id).filter(|_| !run.is_stopped());
        let download = download.ok_or_else(|| Error::new(CANCELED))?;
        download.parts = dir.to_owned();
        self.save(download)
    }

    /// Ends an attempt, and returns how it went unless it was canceled, or
    /// goes on later.
    pub(super) fn finish(&self, run: &Run, outcome: Outcome) -> Option<Download> {
        let mut state = self.state();
        let id = &run.download.id;
        if let Some(index) = state.attempts.iter().position(|a| a.id == *id) {
            parts::delete(&state.attempts.swap_remove(index).leftover);
        }
        let mut finished = None;
        let progress = state.get(id).map(|d| d.progress);
        if !run.is_stopped()
            && let Some(progress) = progress
        {
            let is_offline = matches!(outcome, Outcome::Offline);
            let is_put_off = matches!(outcome, Outcome::Offline | Outcome::Broke(_))
                && state.put_off(id, progress, is_offline).is_some();
            if !is_put_off {
                state.waits.retain(|wait| wait.id != *id);
            }
            let download = state.get(id)?;
            download.clear_pace();
            match outcome {
                Outcome::Saved(path) => {
                    download.reset(Status::Completed);
                    download.progress = 1.0;
                    download.path = path;
                    parts::delete(&std::mem::take(&mut download.parts));
                }
                Outcome::Offline if is_put_off => {
                    download.status = Status::Queued;
                    download.error = "There's no internet. It goes on once that's back.".into();
                }
                Outcome::Broke(e) if is_put_off => {
                    download.status = Status::Queued;
                    download.error =
                        format!("{}. It's tried again soon.", e.0.trim_end_matches('.'));
                }
                Outcome::Offline => {
                    download.status = Status::Failed;
                    download.error = "There was no internet for a day.".into();
                }
                Outcome::Failed(e) | Outcome::Broke(e) => {
                    download.status = Status::Failed;
                    download.error = e.0;
                }
            }
            self.keep(download);
            finished = (!is_put_off).then(|| download.clone());
        }
        self.announce();
        finished
    }

    /// Stops everything, for the app to close. It goes on the next time.
    pub fn close(&self) {
        let mut state = self.state();
        state.is_closing = true;
        for attempt in &state.attempts {
            attempt.is_stopped.store(true, Ordering::Release);
        }
        self.changed.notify_all();
        let started = Instant::now();
        while !state.attempts.is_empty() && started.elapsed() < Duration::from_secs(5) {
            let waited = self.changed.wait_timeout(state, Duration::from_secs(1));
            state = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    fn announce(&self) {
        self.changed.notify_all();
        self.window.redraw();
    }

    fn keep(&self, download: &Download) {
        if let Err(e) = self.save(download) {
            crate::log!("downloads: {e}");
        }
    }

    fn save(&self, download: &Download) -> Result<()> {
        self.db.conn().execute(
            "INSERT OR REPLACE INTO downloads(id, data, created_at) VALUES(?1, ?2, ?3)",
            params![download.id, to_json(download), download.created_at],
        )?;
        Ok(())
    }
}

fn load(db: &Db) -> Result<Vec<Download>> {
    let conn = db.conn();
    let mut stmt = conn.prepare("SELECT data FROM downloads ORDER BY created_at")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    let rows = rows.collect::<Result<Vec<_>, _>>()?;
    Ok(rows
        .iter()
        .filter_map(|raw| serde_json::from_str(raw).ok())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn episode(episode: i32) -> Download {
        Download {
            media_id: 1,
            episode,
            ..Download::default()
        }
    }

    fn open(db: &Arc<Db>) -> Downloads {
        Downloads::new(Arc::clone(db), Window::default())
    }

    #[test]
    fn goes_through_the_queue_in_order() {
        let db = Arc::new(Db::in_memory());
        let downloads = open(&db);
        for number in [1, 2, 1] {
            downloads.add(episode(number)).unwrap();
        }
        assert_eq!(downloads.active_count(), 2);
        let first = downloads.next().unwrap();
        let second = downloads.next().unwrap();
        assert_eq!((first.download.episode, second.download.episode), (1, 2));

        let done = downloads
            .finish(&first, Outcome::Saved("/a.mp4".into()))
            .unwrap();
        assert_eq!(done.status, Status::Completed);
        let failed = Outcome::Failed(Error::new("no"));
        let failed = downloads.finish(&second, failed).unwrap();
        assert_eq!(failed.error, "no");
        // And so it is the next time.
        let again: Vec<_> = open(&db).all().iter().map(|d| d.status).collect();
        assert_eq!(again, [Status::Failed, Status::Completed]);
    }

    #[test]
    fn a_canceled_attempt_changes_nothing_any_more() {
        let db = Arc::new(Db::in_memory());
        let downloads = open(&db);
        downloads.add(episode(1)).unwrap();
        let run = downloads.next().unwrap();
        let id = run.download.id.clone();
        downloads.cancel(&id);
        assert!(run.is_stopped());
        downloads.retry(&id);
        downloads.update(&run, |d| d.progress = 0.5);
        assert_eq!(downloads.finish(&run, broke()), None);

        let run = downloads.next().unwrap();
        assert_eq!((run.download.id, run.download.progress), (id, 0.0));
    }

    fn broke() -> Outcome {
        Outcome::Broke(Error::new("The connection broke."))
    }

    /// Lets a download that was put off start now.
    fn hurry(downloads: &Downloads) {
        for wait in &mut downloads.state().waits {
            wait.until = Instant::now();
        }
    }

    #[test]
    fn tries_again_after_it_broke_but_not_forever() {
        let db = Arc::new(Db::in_memory());
        let downloads = open(&db);
        downloads.add(episode(1)).unwrap();
        for progress in [0.1, 0.5] {
            for _ in PAUSES {
                let run = downloads.next().unwrap();
                downloads.update(&run, |d| d.progress = progress);
                assert_eq!(downloads.finish(&run, broke()), None);
                let now = &downloads.all()[0];
                assert_eq!((now.status, now.progress), (Status::Queued, progress));
                hurry(&downloads);
            }
        }
        // Without internet it waits as long as it takes, within a day.
        for _ in 0..20 {
            let run = downloads.next().unwrap();
            assert_eq!(downloads.finish(&run, Outcome::Offline), None);
            hurry(&downloads);
        }
        let run = downloads.next().unwrap();
        let failed = downloads.finish(&run, broke()).unwrap();
        assert_eq!(failed.status, Status::Failed);
        assert!(downloads.state().waits.is_empty());
    }

    #[test]
    fn what_is_there_stays_until_its_given_up() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::in_memory());
        let downloads = open(&db);
        let start = || {
            let run = downloads.next().unwrap();
            let parts = parts::folder(dir.path(), &run.download.id);
            downloads.keep_parts_in(&run, &parts).unwrap();
            parts::create(&parts).unwrap();
            downloads.update(&run, |d| d.progress = 0.4);
            (run, parts)
        };
        downloads.add(episode(1)).unwrap();
        let (run, parts) = start();
        let id = run.download.id.clone();
        downloads.pause(&id);
        downloads.finish(&run, broke());
        let paused = open(&db).all().remove(0);
        assert_eq!((paused.status, paused.progress), (Status::Paused, 0.4));
        assert!(parts.is_dir() && paused.parts == parts);

        // Asking for it again has it go on.
        downloads.add(episode(1)).unwrap();
        assert_eq!(downloads.all().len(), 1);
        let (run, _) = start();
        downloads.cancel(&id);
        // It may still write there.
        assert!(parts.is_dir());
        downloads.finish(&run, broke());
        assert!(!parts.exists());

        downloads.retry(&id);
        let (run, _) = start();
        let failed = Outcome::Failed(Error::new("no"));
        assert_eq!(downloads.finish(&run, failed).unwrap().progress, 0.4);
        assert!(parts.is_dir());
        downloads.clear_finished();
        assert!(!parts.exists());
        // Nothing else is ever deleted.
        parts::delete(dir.path());
        assert!(dir.path().is_dir());
    }

    #[test]
    fn goes_on_with_what_was_interrupted() {
        let db = Arc::new(Db::in_memory());
        let downloads = open(&db);
        downloads.add(episode(1)).unwrap();
        let run = downloads.next().unwrap();
        downloads.update(&run, |d| d.status = Status::Downloading);
        assert_eq!(open(&db).next().unwrap().download.episode, 1);
        downloads.clear_finished();
        assert_eq!(downloads.all().len(), 1);
        downloads.remove(&run.download.id);
        assert!(open(&db).all().is_empty());
    }
}
