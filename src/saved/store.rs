//! What's saved here of the others' libraries, and what's still to come: kept
//! in the database, for it to go on after a start.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use data_encoding::HEXLOWER;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::anilist::{Media, MediaId};
use crate::db::Db;
use crate::library::{Host, LocalFile};
use crate::util::text::file_name;
use crate::util::{Result, files, unix_now};

const KEY: &str = "saved:";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// For its turn, or for the computer it's on.
    #[default]
    Waiting,
    Saving,
    Done,
    Failed,
    /// It goes as soon as nothing writes it any more.
    Removed,
}

/// A file of another computer's that's saved here, or is to be.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Item {
    /// As the library here has it, by the path that says which computer it's
    /// on.
    pub file: LocalFile,
    /// What that computer is called.
    pub host: String,
    pub media: Option<Arc<Media>>,
    pub status: Status,
    pub so_far: u64,
    /// Another once the file there was changed.
    pub version: String,
    /// Why it isn't saved, or not yet.
    pub error: String,
    pub added_at: i64,
    /// It was watched and is to go, once nothing plays it any more.
    pub is_leaving: bool,
    /// Bytes a second, while it's being saved.
    #[serde(skip)]
    pub speed: u64,
}

impl Item {
    pub fn path(&self) -> &Path {
        &self.file.path
    }

    pub fn size(&self) -> u64 {
        u64::try_from(self.file.size).unwrap_or(0)
    }

    /// The id of the computer it's from.
    pub fn host_id(&self) -> &str {
        Host::parse(self.path()).map_or("", |(id, _)| id)
    }

    /// What its folder and its place in the database are called.
    fn key(&self) -> String {
        let hash = Sha256::digest(self.path().to_string_lossy().as_bytes());
        HEXLOWER.encode(&hash[..12])
    }
}

/// An attempt at saving one. Once it's stopped, it changes nothing any more.
pub struct Run {
    /// As it was at the start.
    pub item: Item,
    pub started: Instant,
    /// How much there was then.
    pub had: u64,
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
    items: Vec<Item>,
    /// The file that's being saved, until its attempt has ended.
    run: Option<(PathBuf, Arc<AtomicBool>)>,
    is_closing: bool,
}

impl State {
    fn get(&mut self, path: &Path) -> Option<&mut Item> {
        self.items.iter_mut().find(|item| item.path() == path)
    }

    /// Has an attempt end, if there is one at this file.
    fn stop(&self, path: &Path) -> bool {
        let run = self.run.as_ref().filter(|(of, _)| of == path);
        run.inspect(|(_, is_stopped)| is_stopped.store(true, Ordering::Release))
            .is_some()
    }
}

pub struct Saved {
    db: Arc<Db>,
    dir: PathBuf,
    state: Mutex<State>,
    changed: Condvar,
}

impl Saved {
    /// What was interrupted waits to go on.
    pub fn load(db: &Arc<Db>, dir: PathBuf) -> Self {
        let mut saved = Self {
            db: Arc::clone(db),
            dir,
            state: Mutex::default(),
            changed: Condvar::new(),
        };
        let mut items: Vec<Item> = db.kv_with_prefix(KEY);
        items.sort_by_key(|item| (item.added_at, item.file.episode));
        for item in &mut items {
            let here = fs::metadata(saved.place(item)).map(|file| file.len());
            if item.status == Status::Saving {
                item.status = Status::Waiting;
            } else if item.status == Status::Done && here.ok() != Some(item.size()) {
                item.status = Status::Failed;
                item.so_far = 0;
                "Its file is gone.".clone_into(&mut item.error);
            }
        }
        let gone = items.iter().filter(|i| i.status == Status::Removed);
        let gone: Vec<_> = gone.map(|item| item.path().to_owned()).collect();
        saved.state = Mutex::new(State {
            items,
            ..State::default()
        });
        if let Err(e) = saved.remove(&gone) {
            crate::log!("saved: {e}");
        }
        saved
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// How much room there is where it's saved.
    pub fn free(&self) -> Option<u64> {
        let dir = self.dir.ancestors().find(|dir| dir.is_dir())?;
        files::space(dir).map(|(_, free)| free)
    }

    /// The oldest first.
    pub fn all(&self) -> Vec<Item> {
        let state = self.state();
        let there = state.items.iter().filter(|i| i.status != Status::Removed);
        there.cloned().collect()
    }

    /// How many are to be saved yet.
    pub fn count_left(&self) -> usize {
        let is_left = |i: &&Item| matches!(i.status, Status::Waiting | Status::Saving);
        self.state().items.iter().filter(is_left).count()
    }

    pub fn is_saving(&self) -> bool {
        self.state().run.is_some()
    }

    /// Where a file is once it's saved: in a folder of its own, with its
    /// subtitles.
    pub fn place(&self, item: &Item) -> PathBuf {
        let name = item.file.name();
        let (stem, extension) = name.rsplit_once('.').unwrap_or((&name, "mkv"));
        let name = format!("{}.{extension}", file_name(stem));
        self.dir.join(item.key()).join(name)
    }

    /// The files of others with what's saved of them: those are here also
    /// when the computer they're from isn't.
    pub fn with_copies(&self, mut files: Vec<LocalFile>) -> Vec<LocalFile> {
        let state = self.state();
        let done = state.items.iter().filter(|i| i.status == Status::Done);
        let mut copies: HashMap<&Path, &Item> = done.map(|i| (i.path(), i)).collect();
        for file in &mut files {
            file.saved = copies.remove(&*file.path).map(|item| self.place(item));
        }
        files.extend(copies.into_values().map(|item| LocalFile {
            host: Some(Arc::new(Host {
                id: item.host_id().to_owned(),
                name: item.host.clone(),
            })),
            saved: Some(self.place(item)),
            ..item.file.clone()
        }));
        files
    }

    /// Has files saved, unless they are already. One that failed is tried
    /// again.
    pub fn add(&self, files: Vec<(LocalFile, Option<Arc<Media>>)>) -> Result<()> {
        let mut state = self.state();
        for (file, media) in files {
            if let Some(item) = state.get(&file.path) {
                if matches!(item.status, Status::Failed | Status::Removed) {
                    item.status = Status::Waiting;
                    item.error.clear();
                    self.keep(item)?;
                }
                continue;
            }
            let host = file.host.as_ref();
            let item = Item {
                host: host.map(|host| host.name.clone()).unwrap_or_default(),
                file,
                media,
                added_at: unix_now(),
                ..Item::default()
            };
            self.keep(&item)?;
            state.items.push(item);
        }
        self.changed.notify_all();
        Ok(())
    }

    /// Deletes what's here of these files, and doesn't save the rest.
    pub fn remove(&self, paths: &[PathBuf]) -> Result<()> {
        let mut state = self.state();
        for path in paths {
            let is_running = state.stop(path);
            let Some(item) = state.get(path) else {
                continue;
            };
            item.status = Status::Removed;
            self.keep(item)?;
            // It may still write: then it goes when that ends.
            if !is_running {
                self.delete(&mut state, path)?;
            }
        }
        self.changed.notify_all();
        Ok(())
    }

    fn delete(&self, state: &mut State, path: &Path) -> Result<()> {
        let Some(item) = state.get(path) else {
            return Ok(());
        };
        let folder = self.dir.join(item.key());
        if folder.exists() {
            fs::remove_dir_all(folder)?;
        }
        self.db.delete_kv(&format!("{KEY}{}", item.key()))?;
        state.items.retain(|item| item.path() != path);
        Ok(())
    }

    /// An episode was watched: what's saved of it goes soon.
    pub fn watched(&self, id: MediaId, episode: i32) {
        let mut state = self.state();
        let of_it = |i: &&mut Item| (i.file.media_id, i.file.episode) == (id, episode);
        for item in state.items.iter_mut().filter(of_it) {
            item.is_leaving = item.status == Status::Done;
            self.keep_or_log(item);
        }
        self.changed.notify_all();
    }

    /// Waits until there may be something to do. `false` once the app closes.
    pub(super) fn wait(&self, idle: Duration) -> bool {
        let mut state = self.state();
        while !state.is_closing && !state.items.iter().any(|i| i.status == Status::Waiting) {
            if state.items.iter().any(|item| item.is_leaving) {
                self.rest_with(state, idle);
                return !self.state().is_closing;
            }
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        !state.is_closing
    }

    /// Waits a moment, or until something changes.
    pub(super) fn rest(&self, time: Duration) {
        self.rest_with(self.state(), time);
    }

    fn rest_with(&self, state: MutexGuard<'_, State>, time: Duration) {
        let waited = self.changed.wait_timeout(state, time);
        drop(waited.unwrap_or_else(PoisonError::into_inner));
    }

    /// Starts on the first that waits and whose computer `is_there`.
    pub(super) fn next(&self, is_there: impl Fn(&Item) -> bool) -> Option<Run> {
        let mut state = self.state();
        if state.is_closing {
            return None;
        }
        let waiting = state.items.iter_mut();
        let mut waiting = waiting.filter(|item| item.status == Status::Waiting);
        let item = waiting.find(|item| is_there(item))?;
        item.status = Status::Saving;
        item.error.clear();
        let item = item.clone();
        let is_stopped = Arc::<AtomicBool>::default();
        state.run = Some((item.path().to_owned(), Arc::clone(&is_stopped)));
        Some(Run {
            started: Instant::now(),
            had: item.so_far,
            item,
            is_stopped,
        })
    }

    /// Changes what's known of a file while it's saved. `is_kept` for what a
    /// start later has to know.
    pub(super) fn update(&self, run: &Run, is_kept: bool, change: impl FnOnce(&mut Item)) {
        if let Some(item) = self.state().get(run.item.path()) {
            change(item);
            if is_kept {
                self.keep_or_log(item);
            }
        }
    }

    /// Ends an attempt.
    pub(super) fn finish(&self, run: &Run, status: Status, error: String) {
        let mut state = self.state();
        state.run = None;
        let path = run.item.path();
        if state.get(path).is_some_and(|i| i.status == Status::Removed) {
            if let Err(e) = self.delete(&mut state, path) {
                crate::log!("saved: {e}");
            }
        } else if let Some(item) = state.get(path) {
            item.status = status;
            item.error = error;
            item.speed = 0;
            self.keep_or_log(item);
        }
        self.changed.notify_all();
    }

    /// Stops saving, for the app to close. It goes on the next time.
    pub fn close(&self) {
        let mut state = self.state();
        state.is_closing = true;
        self.changed.notify_all();
        if let Some((_, is_stopped)) = &state.run {
            is_stopped.store(true, Ordering::Release);
        }
        let started = Instant::now();
        while state.run.is_some() && started.elapsed() < Duration::from_secs(5) {
            let waited = self.changed.wait_timeout(state, Duration::from_secs(1));
            state = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    fn keep(&self, item: &Item) -> Result<()> {
        self.db.set_kv(&format!("{KEY}{}", item.key()), item)
    }

    fn keep_or_log(&self, item: &Item) {
        if let Err(e) = self.keep(item) {
            crate::log!("saved: {e}");
        }
    }
}
