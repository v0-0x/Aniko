//! What's to be downloaded and what was, kept in the database.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::anilist::MediaId;
use crate::db::{Db, to_json};
use crate::desktop::Window;
use crate::library::Moves;
use crate::settings::StreamMode;
use crate::util::Result;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Queued,
    /// Looking for the stream.
    Resolving,
    Downloading,
    Completed,
    Failed,
    Canceled,
}

impl Status {
    pub fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Resolving | Self::Downloading)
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
    pub error: String,
    /// The file it was saved as.
    pub path: PathBuf,
    /// In milliseconds since 1970.
    pub created_at: i64,
}

impl Download {
    /// Forgets how it went.
    fn reset(&mut self, status: Status) {
        self.status = status;
        self.clear_pace();
        if status == Status::Queued {
            self.progress = 0.0;
            self.error.clear();
        }
    }

    fn clear_pace(&mut self) {
        self.speed.clear();
        self.left.clear();
        self.so_far.clear();
    }
}

/// An attempt at a download. It goes on for a moment after being canceled,
/// and changes nothing any more then.
pub struct Run {
    /// As it was at the start.
    pub download: Download,
    is_stopped: Arc<AtomicBool>,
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
    /// The attempts that haven't ended, by the download's id.
    runs: Vec<(String, Arc<AtomicBool>)>,
    is_closing: bool,
}

impl State {
    fn get(&mut self, id: &str) -> Option<&mut Download> {
        self.downloads.iter_mut().find(|d| d.id == id)
    }

    /// Has a download's attempt end, if there is one.
    fn stop(&self, id: &str) {
        for (_, is_stopped) in self.runs.iter().filter(|(run, _)| run == id) {
            is_stopped.store(true, Ordering::Release);
        }
    }
}

pub struct Downloads {
    db: Arc<Db>,
    window: Window,
    state: Mutex<State>,
    changed: Condvar,
}

impl Downloads {
    /// Those that the app's end interrupted start again.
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
        if state
            .downloads
            .iter()
            .any(|d| d.status.is_active() && is_same(d))
        {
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
        if let Some(download) = state.get(id).filter(|d| d.status.is_active()) {
            download.reset(Status::Canceled);
            self.keep(download);
            state.stop(id);
        }
        self.announce();
    }

    pub fn retry(&self, id: &str) {
        let mut state = self.state();
        if let Some(download) = state.get(id).filter(|d| !d.status.is_active()) {
            download.reset(Status::Queued);
            self.keep(download);
        }
        self.announce();
    }

    /// Takes one off the list. What was downloaded stays.
    pub fn remove(&self, id: &str) {
        self.remove_if(|d| d.id == id);
    }

    pub fn clear_finished(&self) {
        self.remove_if(|d| !d.status.is_active());
    }

    fn remove_if(&self, is_unwanted: impl Fn(&Download) -> bool) {
        let mut state = self.state();
        let all = std::mem::take(&mut state.downloads);
        let (unwanted, kept) = all.into_iter().partition(is_unwanted);
        state.downloads = kept;
        for Download { id, .. } in unwanted {
            state.stop(&id);
            let conn = self.db.conn();
            if let Err(e) = conn.execute("DELETE FROM downloads WHERE id = ?1", [&id]) {
                crate::log!("downloads: {e}");
            }
        }
        self.announce();
    }

    /// Has those that are done know where their files are now.
    pub fn follow(&self, moves: &Moves) {
        for download in &mut self.state().downloads {
            if let Some(to) = moves.of(&download.path) {
                download.path = to;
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
            let is_waiting = |d: &&Download| {
                d.status == Status::Queued && !state.runs.iter().any(|(id, _)| *id == d.id)
            };
            if let Some(download) = state.downloads.iter().find(is_waiting).cloned() {
                let is_stopped = Arc::new(AtomicBool::new(false));
                let run = (download.id.clone(), Arc::clone(&is_stopped));
                state.runs.push(run);
                return Some(Run {
                    download,
                    is_stopped,
                });
            }
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Changes what an attempt's download is up to.
    pub(super) fn update(&self, run: &Run, change: impl FnOnce(&mut Download)) {
        let mut state = self.state();
        if !run.is_stopped()
            && let Some(download) = state.get(&run.download.id)
        {
            change(download);
            self.window.redraw();
        }
    }

    /// Ends an attempt, and returns how it went unless it was canceled.
    pub(super) fn finish(&self, run: &Run, result: Result<PathBuf>) -> Option<Download> {
        let mut state = self.state();
        state.runs.retain(|(id, _)| *id != run.download.id);
        let mut finished = None;
        if !run.is_stopped()
            && let Some(download) = state.get(&run.download.id)
        {
            download.clear_pace();
            match result {
                Ok(path) => {
                    download.status = Status::Completed;
                    download.progress = 1.0;
                    download.path = path;
                }
                Err(e) => {
                    download.status = Status::Failed;
                    download.error = e.0;
                }
            }
            self.keep(download);
            finished = Some(download.clone());
        }
        self.announce();
        finished
    }

    /// Stops everything, for the app to close. It goes on the next time.
    pub fn close(&self) {
        let mut state = self.state();
        state.is_closing = true;
        for (_, is_stopped) in &state.runs {
            is_stopped.store(true, Ordering::Release);
        }
        self.changed.notify_all();
        let started = Instant::now();
        while !state.runs.is_empty() && started.elapsed() < Duration::from_secs(5) {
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
    use crate::util::Error;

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

        let done = downloads.finish(&first, Ok("/a.mp4".into())).unwrap();
        assert_eq!(done.status, Status::Completed);
        let failed = downloads.finish(&second, Err(Error::new("no"))).unwrap();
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
        assert_eq!(downloads.finish(&run, Err(Error::new("stopped"))), None);

        let run = downloads.next().unwrap();
        assert_eq!((run.download.id, run.download.progress), (id, 0.0));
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
