//! Episodes from another computer's library, saved on this device: they play
//! without that computer, and without any connection.

mod store;
#[cfg(test)]
mod tests;

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::thread;
use std::time::Duration;

use self::store::Run;
pub use self::store::{Item, Saved, Status};
use crate::backend::{Backend, NoticeKind};
use crate::library::LocalFile;
use crate::share::Trouble;
use crate::util::format::{count, file_size};
use crate::util::{Error, Result};

/// What stays free: a device without any room stops working well.
const RESERVE: u64 = 500 << 20;

/// How long to wait before a computer is asked again that was away.
const AGAIN: Duration = Duration::from_secs(4);

/// How long after its player's last word a watched one goes, and how often
/// that's looked at.
const PLAYED: Duration = Duration::from_secs(20 * 60);
const LOOK: Duration = Duration::from_secs(60);

const CHUNK: usize = 256 << 10;

/// Saves what's to be saved, one after another, for as long as the app runs.
pub fn start(backend: &Arc<Backend>) {
    keep_known(backend);
    // It's the backend's: a strong link would keep both.
    let backend = Arc::downgrade(backend);
    let work = move || while go_on(&backend).is_some() {};
    if let Err(e) = thread::Builder::new().name("saving".into()).spawn(work) {
        crate::log!("saved: {e}");
    }
}

/// What the saved ones are of has to be known offline too, however long ago
/// it was looked up.
fn keep_known(b: &Backend) {
    let media = b.saved.all().into_iter().filter_map(|item| item.media);
    let media = media.filter(|media| b.anilist.known_media(media.id).is_none());
    b.anilist.remember(&media.collect::<Vec<_>>());
}

/// `None` once the app closes.
fn go_on(backend: &Weak<Backend>) -> Option<()> {
    let saved = Arc::clone(&backend.upgrade()?.saved);
    if !saved.wait(LOOK) {
        return None;
    }
    let b = backend.upgrade()?;
    remove_watched(&b);
    // One that doesn't share any more has its files fail.
    let is_there = |item: &Item| b.sharing.is_there(item.host_id()).unwrap_or(true);
    let is_done = match saved.next(is_there) {
        Some(run) => save(&b, &run),
        None => false,
    };
    drop(b);
    if !is_done {
        saved.rest(AGAIN);
    }
    Some(())
}

/// Saves one, and says whether to go on with the next at once.
fn save(b: &Arc<Backend>, run: &Run) -> bool {
    b.changed();
    let result = fetch(b, run);
    let (status, error, is_done) = match result {
        Ok(()) => (Status::Done, String::new(), true),
        Err(_) if run.is_stopped() => (Status::Waiting, String::new(), true),
        Err(Trouble::Away(e)) => (Status::Waiting, e.0, false),
        Err(Trouble::Lasting(e)) => (Status::Failed, e.0, true),
    };
    b.saved.finish(run, status, error.clone());
    b.reload_files();
    if status == Status::Failed {
        let name = run.item.file.name();
        b.notify(NoticeKind::Error, format!("{name} wasn't saved. {error}"));
    }
    is_done
}

fn fetch(b: &Arc<Backend>, run: &Run) -> Result<(), Trouble> {
    let item = &run.item;
    b.sharing.is_there(item.host_id())?;
    if let Some(reason) = b.sharing.refusal(b, item.file.media_id) {
        return Err(Error(reason.message()).into());
    }
    let to = b.saved.place(item);
    let folder = to.parent().ok_or_else(|| Error::new("It has no place."))?;
    fs::create_dir_all(folder).map_err(Error::from)?;
    if let Err(e) = b.sharing.save_subtitles(b, item.path(), &to) {
        crate::log!("saved: subtitles: {e}");
    }
    let part = part_of(&to);
    fetch_video(b, run, &part)?;
    fs::rename(&part, &to).map_err(Error::from)?;
    Ok(())
}

/// What a file is called until all of it is there.
fn part_of(path: &Path) -> PathBuf {
    path.with_added_extension("part")
}

/// Fetches what isn't there yet. After each part it's sure to be on the
/// disk, and only then counted: that's where it goes on another time.
fn fetch_video(b: &Backend, run: &Run, to: &Path) -> Result<(), Trouble> {
    let mut file = open(to)?;
    let (mut from, mut version) = (run.item.so_far, run.item.version.clone());
    let mut size = run.item.size();
    if file.metadata().map_err(Error::from)?.len() < from {
        from = 0;
    }
    loop {
        let part = b.sharing.part(b, run.item.path(), from, &version)?;
        let Some(part) = part.filter(|part| from == 0 || part.size == size) else {
            // It was changed there: from the start.
            from = 0;
            continue;
        };
        if from == 0 {
            version.clone_from(&part.version);
        }
        size = part.size;
        check_room(b, size.saturating_sub(from))?;
        file.set_len(from).map_err(Error::from)?;
        file.seek(SeekFrom::Start(from)).map_err(Error::from)?;
        let came = write(b, run, part.body, &mut file, from);
        file.sync_data().map_err(Error::from)?;
        from = file.stream_position().map_err(Error::from)?;
        b.saved.update(run, true, |item| {
            item.file.size = i64::try_from(size).unwrap_or(i64::MAX);
            item.so_far = from;
            item.version.clone_from(&version);
        });
        came?;
        if from == size {
            return Ok(());
        }
    }
}

fn open(path: &Path) -> Result<File> {
    let mut options = OpenOptions::new();
    let options = options.write(true).create(true).truncate(false);
    Ok(options.open(path)?)
}

/// Writes a part as it comes.
fn write(
    b: &Backend,
    run: &Run,
    mut part: impl Read,
    file: &mut File,
    mut at: u64,
) -> Result<(), Trouble> {
    let mut chunk = vec![0; CHUNK];
    loop {
        if run.is_stopped() {
            return Err(Error::new("Stopped").into());
        }
        let read = part.read(&mut chunk);
        let read = read.map_err(|e| {
            let text = format!("The connection to {} broke off: {e}", run.item.host);
            Trouble::Away(Error(text))
        })?;
        if read == 0 {
            return Ok(());
        }
        file.write_all(&chunk[..read]).map_err(Error::from)?;
        at += read as u64;
        let took = run.started.elapsed().as_secs_f64();
        b.saved.update(run, false, |item| {
            item.so_far = at;
            item.speed = (at.saturating_sub(run.had) as f64 / took.max(0.1)) as u64;
        });
    }
}

fn check_room(b: &Backend, needed: u64) -> Result<()> {
    let Some(free) = b.saved.free() else {
        return Ok(());
    };
    let usable = free.saturating_sub(RESERVE);
    if needed <= usable {
        return Ok(());
    }
    Err(Error(format!(
        "It needs {}, and only {} is free for it. Remove something first.",
        file_size(i64::try_from(needed).unwrap_or(i64::MAX)),
        file_size(i64::try_from(usable).unwrap_or(i64::MAX)),
    )))
}

/// Has files of others saved here, if there's room for all of them.
pub fn add(b: &Backend, paths: &[PathBuf]) -> Result<()> {
    let index = b.files();
    let mut wanted = Vec::new();
    for path in paths {
        let file = index.find(path).filter(|file| file.host.is_some());
        let file = file.ok_or_else(|| Error::new("That computer doesn't have it any more."))?;
        if file.saved.is_none() {
            wanted.push(file);
        }
    }
    // Together with what still comes.
    let all = b.saved.all();
    let is_coming = |item: &&Item| matches!(item.status, Status::Waiting | Status::Saving);
    let is_wanted = |item: &&Item| wanted.iter().any(|file| file.path == item.path());
    let coming = all.iter().filter(|i| is_coming(i) || is_wanted(i));
    let coming: u64 = coming.map(|i| i.size().saturating_sub(i.so_far)).sum();
    let new = wanted.iter();
    let new = new.filter(|file| !all.iter().any(|item| item.path() == file.path));
    let new: u64 = new.map(|file| u64::try_from(file.size).unwrap_or(0)).sum();
    check_room(b, coming + new).map_err(|e| Error(format!("There isn't enough room. {e}")))?;
    let known = |file: &LocalFile| (file.clone(), b.anilist.known_media(file.media_id));
    b.saved.add(wanted.into_iter().map(known).collect())?;
    b.changed();
    Ok(())
}

/// Deletes what's saved of these files.
pub fn remove(b: &Backend, paths: &[PathBuf]) -> Result<()> {
    let removed = b.saved.remove(paths);
    b.reload_files();
    removed
}

/// Removes what was watched, once nothing plays it any more.
fn remove_watched(b: &Backend) {
    let all = b.saved.all().into_iter();
    let leaving = all.filter(|i| i.is_leaving && !b.server.plays_file(&b.saved.place(i), PLAYED));
    let leaving: Vec<PathBuf> = leaving.map(|item| item.path().to_owned()).collect();
    if !leaving.is_empty() {
        crate::log!("saved: {} watched, removed", count(leaving.len(), "file"));
        b.report(remove(b, &leaving));
    }
}
