//! Sending files from here into the library of another computer.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::Deserialize;
use url::form_urlencoded;

use super::call::{Call, Target};
use super::reception::{Folders, PIECE, Stand};
use super::{Sharing, lock};
use crate::backend::Backend;
use crate::library::{is_subtitles, is_video};
use crate::manga::series_of;
use crate::util::{Error, Result};

const PATH: &str = "/api/peer/upload";

/// A piece may take this long on a slow network.
const PATIENCE: Duration = Duration::from_secs(5 * 60);

/// How often a piece that didn't arrive is sent again, and after how long.
const TRIES: u32 = 5;
const WAIT: Duration = Duration::from_secs(3);

/// How deep folders are looked into.
const MAX_DEPTH: usize = 12;

/// The folder manga goes to, by its name instead of its number.
pub const MANGA: &str = "manga";

/// A file to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub path: PathBuf,
    /// Where it goes in the folder there.
    pub to: String,
    pub size: u64,
}

/// How sending a file went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    Waiting,
    /// How many bytes are there.
    Sending(u64),
    Done,
    /// It was there before.
    WasThere,
    Failed(String),
}

/// A file being sent, or that was.
#[derive(Debug, Clone, PartialEq)]
pub struct Sent {
    pub item: Item,
    pub progress: Progress,
}

/// The files on their way to a computer.
#[derive(Default)]
pub struct Uploads(Mutex<State>);

#[derive(Default)]
struct State {
    all: Vec<Sent>,
    waiting: VecDeque<usize>,
    /// What stops the thread that sends them, while there's one.
    run: Option<Arc<AtomicBool>>,
}

/// Whether it's a file a library has: a video, or subtitles for one.
fn is_for_a_library(path: &Path) -> bool {
    is_video(path) || is_subtitles(path)
}

/// A chapter, or what's known of its manga.
fn is_for_manga(path: &Path) -> bool {
    let end = path.extension().unwrap_or_default().to_string_lossy();
    ["cbz", "json", "jpg"]
        .iter()
        .any(|e| end.eq_ignore_ascii_case(e))
}

/// These files, and the videos and subtitles in these folders.
pub fn find_items(paths: &[PathBuf]) -> Vec<Item> {
    find(paths, is_for_a_library)
}

/// The manga that were downloaded to a folder.
pub fn find_manga(dir: &Path) -> Vec<Item> {
    let folders = dir.read_dir().into_iter().flatten().flatten();
    let folders = folders.map(|entry| entry.path());
    let folders: Vec<_> = folders.filter(|path| series_of(path).is_some()).collect();
    find(&folders, is_for_manga)
}

/// Any file that was chosen itself; of what's in a folder, only what's wanted.
fn find(paths: &[PathBuf], is_wanted: fn(&Path) -> bool) -> Vec<Item> {
    let mut items = Vec::new();
    for path in paths {
        let parent = path.parent().unwrap_or(path);
        let is_wanted = if path.is_dir() {
            is_wanted
        } else {
            |_: &Path| true
        };
        add_items(path, parent, is_wanted, MAX_DEPTH, &mut items);
    }
    items.sort_by(|a, b| a.to.cmp(&b.to));
    items.dedup();
    items
}

fn add_items(
    path: &Path,
    from: &Path,
    is_wanted: fn(&Path) -> bool,
    depth: usize,
    items: &mut Vec<Item>,
) {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    // Links aren't followed: they may lead round in circles.
    let Ok(about) = path.symlink_metadata() else {
        return;
    };
    if name.starts_with('.') || depth == 0 {
        return;
    }
    if about.is_dir() {
        for entry in path.read_dir().into_iter().flatten().flatten() {
            add_items(&entry.path(), from, is_wanted, depth - 1, items);
        }
    } else if about.is_file() && is_wanted(path) {
        let names: Vec<_> = path
            .strip_prefix(from)
            .unwrap_or(path)
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect();
        items.push(Item {
            path: path.to_owned(),
            to: names.join("/"),
            size: about.len(),
        });
    }
}

impl Uploads {
    pub fn all(&self) -> Vec<Sent> {
        lock(&self.0).all.clone()
    }

    pub fn is_running(&self) -> bool {
        lock(&self.0).run.is_some()
    }

    /// Stops after the piece that's on its way, and forgets everything.
    pub fn stop(&self) {
        let state = std::mem::take(&mut *lock(&self.0));
        if let Some(is_stopped) = state.run {
            is_stopped.store(true, Ordering::Release);
        }
    }

    fn add(&self, items: Vec<Item>) -> Option<Arc<AtomicBool>> {
        let mut state = lock(&self.0);
        for item in items {
            let index = state.all.len();
            state.waiting.push_back(index);
            state.all.push(Sent {
                item,
                progress: Progress::Waiting,
            });
        }
        if state.run.is_some() {
            return None;
        }
        let is_stopped = Arc::new(AtomicBool::new(false));
        state.run = Some(Arc::clone(&is_stopped));
        Some(is_stopped)
    }

    /// What's sent next, unless it's all been or it was stopped.
    fn next(&self, is_stopped: &AtomicBool) -> Option<(usize, Item)> {
        let mut state = lock(&self.0);
        if is_stopped.load(Ordering::Acquire) {
            return None;
        }
        let next = state.waiting.pop_front();
        let next = next.and_then(|i| Some((i, state.all.get(i)?.item.clone())));
        if next.is_none() {
            state.run = None;
        }
        next
    }

    fn set(&self, is_stopped: &AtomicBool, index: usize, progress: Progress) {
        let mut state = lock(&self.0);
        if !is_stopped.load(Ordering::Acquire)
            && let Some(sent) = state.all.get_mut(index)
        {
            sent.progress = progress;
        }
    }
}

/// How another computer answers about an upload: also when it refuses.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Reply {
    #[serde(flatten)]
    stand: Stand,
    error: String,
}

impl Sharing {
    /// The folders of another one that files can go to.
    pub fn folders_on(&self, b: &Backend, host: &str) -> Result<Folders> {
        Call::get(PATH).json(b, &self.takes_files(host)?)
    }

    fn takes_files(&self, id: &str) -> Result<Target> {
        let known = lock(&self.peers);
        let peer = known.known(id)?;
        if peer.known.shares && peer.known.takes_downloads {
            return Target::of(peer);
        }
        Err(Error(format!(
            "{} doesn't take files from this computer. Turn on “Let it download here” for it there.",
            peer.name()
        )))
    }

    /// Sends files to a folder of another one, one after the other.
    pub fn upload(&self, b: &Arc<Backend>, host: &str, folder: &str, items: Vec<Item>) {
        // Those that are being sent already go on with these.
        let Some(is_stopped) = self.uploads.add(items) else {
            return;
        };
        let (b, host, folder) = (Arc::clone(b), host.to_owned(), folder.to_owned());
        thread::spawn(move || {
            let uploads = &b.sharing.uploads;
            while let Some((index, item)) = uploads.next(&is_stopped) {
                let set = |progress| {
                    uploads.set(&is_stopped, index, progress);
                    b.redraw();
                };
                let sent = b.sharing.takes_files(&host).and_then(|target| {
                    let progressed = |have| {
                        set(Progress::Sending(have));
                        !is_stopped.load(Ordering::Acquire)
                    };
                    b.sharing.send_file(&b, &target, &folder, &item, progressed)
                });
                set(match sent {
                    Ok(true) => Progress::Done,
                    Ok(false) => Progress::WasThere,
                    Err(e) => Progress::Failed(e.0),
                });
            }
            b.redraw();
        });
    }

    /// Sends a file, for as long as `progressed` says to go on. Says whether
    /// any of it had to be sent.
    fn send_file(
        &self,
        b: &Backend,
        target: &Target,
        folder: &str,
        item: &Item,
        progressed: impl Fn(u64) -> bool,
    ) -> Result<bool> {
        let place = |at: Option<u64>| {
            let mut query = form_urlencoded::Serializer::new(format!("{PATH}?"));
            query.append_pair("folder", folder);
            query.append_pair("path", &item.to);
            query.append_pair("total", &item.size.to_string());
            if let Some(at) = at {
                query.append_pair("offset", &at.to_string());
            }
            query.finish()
        };
        let mut file = File::open(&item.path)?;
        let mut have = Self::said(Call::get(&place(None)).send(b, target)?.json()?)?;
        if have.done {
            return Ok(false);
        }
        let mut tries = 0;
        while !have.done {
            if !progressed(have.have) {
                return Err(Error::new("Stopped"));
            }
            file.seek(SeekFrom::Start(have.have))?;
            let mut piece = Vec::new();
            (&mut file).take(PIECE as u64).read_to_end(&mut piece)?;
            // When all of it came but it wasn't finished there, an empty
            // piece does that.
            if piece.is_empty() && have.have < item.size {
                return Err(Error::new("It got smaller while it was sent."));
            }
            let path = place(Some(have.have));
            let call = Call::post_bytes(&path, piece).within(PATIENCE);
            let answer = call.send(b, target);
            let is_lost = answer.is_err();
            let reply: Result<Reply> = answer.and_then(super::call::Answer::json);
            match reply {
                // It's further, or less far, than thought: from there then.
                Ok(reply) if !reply.error.is_empty() && reply.stand.have != have.have => {
                    have.have = reply.stand.have;
                    tries += 1;
                }
                Ok(reply) => {
                    have = Self::said(reply)?;
                    tries = 0;
                }
                Err(e) if !is_lost || tries >= TRIES => return Err(e),
                Err(_) => {
                    tries += 1;
                    thread::sleep(WAIT);
                }
            }
            if tries > TRIES {
                return Err(Error(format!("{} doesn't take it.", target.name)));
            }
        }
        Ok(true)
    }

    fn said(reply: Reply) -> Result<Stand> {
        if reply.error.is_empty() {
            Ok(reply.stand)
        } else {
            Err(Error(reply.error))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_belongs_in_a_library() {
        let dir = tempfile::tempdir().unwrap();
        let show = dir.path().join("Show");
        std::fs::create_dir_all(show.join("S1")).unwrap();
        std::fs::create_dir_all(show.join(".hidden")).unwrap();
        for file in [
            "S1/1.mkv",
            "S1/1.en.srt",
            "S1/notes.txt",
            ".hidden/2.mkv",
            "3.mp4",
        ] {
            std::fs::write(show.join(file), "x").unwrap();
        }
        let to = |paths: &[PathBuf]| -> Vec<String> {
            find_items(paths).into_iter().map(|i| i.to).collect()
        };
        let found = to(std::slice::from_ref(&show));
        assert_eq!(found, ["Show/3.mp4", "Show/S1/1.en.srt", "Show/S1/1.mkv"]);
        // One that's chosen by hand is wanted, whatever it is.
        assert_eq!(to(&[show.join("S1/notes.txt")]), ["notes.txt"]);
    }
}
