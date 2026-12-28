//! Videos in short parts with a list of them (HLS), for players that don't
//! take an endless stream: Safari, and everything on iPhones and iPads.
//!
//! ffmpeg writes the parts to a folder while the player gets them, and waits
//! when it's far ahead.

use std::collections::HashMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use super::plan::{Method, Plan};
use super::probe::Probe;
use super::{Input, complaint, ffmpeg, read_complaints};
use crate::settings::TranscodeSettings;
use crate::util::files;
use crate::util::process::Running;
use crate::util::{Error, Result};

const MAX_SESSIONS: usize = 4;
/// A player that asked for nothing for this long is gone.
const IDLE: Duration = Duration::from_secs(20 * 60);
/// How many parts ffmpeg may be ahead of the player.
const AHEAD: i64 = 45;
/// How much the parts of a video may take, and how much is left for others on
/// the drive.
const MAX_SIZE: u64 = 4 << 30;
const LEAVE_FREE: u64 = 1 << 30;
/// How many parts before the last one that was asked for always stay.
const BEHIND: i64 = 60;
const READY_WITHIN: Duration = Duration::from_secs(60);

const LIST: &str = "index.m3u8";

/// What a player wants to play.
pub struct Start {
    pub settings: TranscodeSettings,
    pub plan: Plan,
    pub probe: Probe,
    pub input: Input,
    /// Seconds, as [`start`](super::start) gave them.
    pub start: f64,
    /// One player: what it played before ends.
    pub client: String,
}

/// A video that can be played now.
#[derive(Debug, Clone)]
pub struct Session {
    pub id: String,
    pub start: f64,
    pub method: Method,
    /// Whether the video is converted too.
    pub is_full: bool,
}

/// A session, as its thread and those who serve it see it.
struct State {
    dir: PathBuf,
    /// The furthest part that was asked for, and the last one.
    asked_for: AtomicI64,
    playing: AtomicI64,
    /// How many of the first parts were deleted.
    gone: AtomicI64,
    used: Mutex<Instant>,
    /// How ffmpeg ended: with what went wrong, if something did.
    ended: Mutex<Option<Option<String>>>,
}

struct Playing {
    client: String,
    state: Arc<State>,
    /// Its thread ends once this is gone.
    _stop: SyncSender<()>,
}

/// All that's played in parts.
pub struct Hls {
    dir: PathBuf,
    sessions: Mutex<HashMap<String, Playing>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Hls {
    /// `dir` is emptied: what's there is from an earlier run.
    pub fn new(dir: PathBuf) -> Self {
        let _ = fs::remove_dir_all(&dir);
        Self {
            dir,
            sessions: Mutex::default(),
        }
    }

    /// Starts a video, and waits until it can be played.
    pub fn open(&self, id: String, wanted: Start) -> Result<Session> {
        let session = Session {
            id: id.clone(),
            start: wanted.start,
            method: wanted.plan.method(),
            is_full: !wanted.plan.copies_video(),
        };
        let dir = self.dir.join(&id);
        fs::create_dir_all(&dir)?;
        let state = Arc::new(State::new(dir));
        let (stop, stopped) = mpsc::sync_channel(0);
        let running = Playing {
            client: wanted.client.clone(),
            state: Arc::clone(&state),
            _stop: stop,
        };
        self.add(id, running);
        // A thread of its own: ffmpeg ends with the one that started it.
        let work = {
            let state = Arc::clone(&state);
            move || {
                let ended = convert(&wanted, &state, &stopped);
                *lock(&state.ended) = Some(ended.err().map(|e| e.0));
                // The parts stay until the player is gone.
                while matches!(stopped.recv_timeout(IDLE), Err(RecvTimeoutError::Timeout))
                    && state.is_used()
                {}
                let _ = fs::remove_dir_all(&state.dir);
            }
        };
        thread::Builder::new().name("video".into()).spawn(work)?;
        let ready = state.wait_ready();
        if ready.is_err() {
            self.stop(&session.id);
        }
        ready.map(|()| session)
    }

    fn add(&self, id: String, session: Playing) {
        let mut sessions = lock(&self.sessions);
        let client = &session.client;
        sessions.retain(|_, s| s.client != *client && s.state.is_used());
        while sessions.len() >= MAX_SESSIONS {
            let used = |(id, s): (&String, &Playing)| (*lock(&s.state.used), id.clone());
            let Some((_, oldest)) = sessions.iter().map(used).min() else {
                break;
            };
            sessions.remove(&oldest);
        }
        sessions.insert(id, session);
    }

    pub fn stop(&self, id: &str) {
        lock(&self.sessions).remove(id);
    }

    fn state(&self, id: &str) -> Option<Arc<State>> {
        let state = Arc::clone(&lock(&self.sessions).get(id)?.state);
        *lock(&state.used) = Instant::now();
        Some(state)
    }

    /// The list of parts there are by now. `address` leads to a session's
    /// parts, and ends with a slash.
    pub fn list(&self, id: &str, address: &str) -> Option<String> {
        let list = fs::read_to_string(self.state(id)?.dir.join(LIST)).ok()?;
        Some(with_address(&list, address))
    }

    /// Where in the list what's still there starts, in seconds.
    pub fn starts_at(&self, id: &str) -> Option<f64> {
        let state = self.state(id)?;
        let list = fs::read_to_string(state.dir.join(LIST)).ok()?;
        let lengths = list
            .lines()
            .filter_map(|line| line.strip_prefix("#EXTINF:"));
        let lengths = lengths.filter_map(|length| length.split(',').next()?.parse::<f64>().ok());
        let gone = state.gone.load(Ordering::Relaxed);
        let gone = lengths.take(usize::try_from(gone).unwrap_or(0));
        Some(gone.fold(0.0, |all, length| all + length))
    }

    /// One of the parts, or what comes before them all.
    pub fn part(&self, id: &str, name: &str) -> Option<File> {
        let state = self.state(id)?;
        match number_of(name) {
            Some(number) => {
                state.asked_for.fetch_max(number, Ordering::Relaxed);
                state.playing.store(number, Ordering::Relaxed);
            }
            None if name == "init.mp4" => {}
            None => return None,
        }
        File::open(state.dir.join(name)).ok()
    }
}

/// Runs ffmpeg until it's done, or the session is stopped.
fn convert(wanted: &Start, state: &State, stopped: &mpsc::Receiver<()>) -> Result<()> {
    crate::log!(
        "video in parts from {:.0}s: {}",
        wanted.start,
        wanted.plan.describe()
    );
    let settings = &wanted.settings;
    let mut command = ffmpeg(settings)?;
    command
        .args((wanted.plan).arguments(settings, &wanted.probe, &wanted.input, wanted.start))
        .args(wanted.plan.as_parts(&state.dir.to_string_lossy()))
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut running = Running::start(&mut command)
        .map_err(|e| Error(format!("ffmpeg couldn't be started: {e}")))?;
    let complaints = running.child().stderr.take();
    let complaints = complaints.map(|err| thread::spawn(move || read_complaints(err)));
    let mut is_paused = false;
    let mut last = 0;
    let status = loop {
        if let Some(status) = running.child().try_wait()? {
            break status;
        }
        let wait = stopped.recv_timeout(Duration::from_millis(500));
        if !matches!(wait, Err(RecvTimeoutError::Timeout)) || !state.is_used() {
            running.wait(|| true)?;
            return Ok(());
        }
        let written = state.written().0;
        if written != last {
            last = written;
            let free = files::space(&state.dir).map_or(u64::MAX, |(_, free)| free);
            state.make_room(if free < LEAVE_FREE { 0 } else { MAX_SIZE });
        }
        let ahead = written - 1 - state.asked_for.load(Ordering::Relaxed);
        let should_pause = ahead > if is_paused { AHEAD / 2 } else { AHEAD };
        if should_pause != is_paused {
            is_paused = should_pause;
            running.pause(is_paused);
        }
    };
    let said = complaints.and_then(|c| c.join().ok()).unwrap_or_default();
    if status.success() {
        return Ok(());
    }
    Err(Error(format!(
        "ffmpeg couldn't convert the video: {}",
        complaint(&said)
    )))
}

/// The parts in a folder, by their number, with how large they are.
fn parts(dir: &Path) -> Vec<(i64, u64, PathBuf)> {
    let files = dir.read_dir().into_iter().flatten().flatten();
    let mut parts: Vec<_> = files
        .filter_map(|file| {
            let number = number_of(file.file_name().to_str()?)?;
            Some((number, file.metadata().ok()?.len(), file.path()))
        })
        .collect();
    parts.sort();
    parts
}

fn number_of(name: &str) -> Option<i64> {
    let number = name.strip_prefix("seg_")?.strip_suffix(".m4s")?;
    let is_one = number.len() >= 5 && number.bytes().all(|b| b.is_ascii_digit());
    is_one.then(|| number.parse().ok()).flatten()
}

impl State {
    fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            asked_for: AtomicI64::new(-1),
            playing: AtomicI64::new(-1),
            gone: AtomicI64::default(),
            used: Mutex::new(Instant::now()),
            ended: Mutex::default(),
        }
    }

    /// Deletes the oldest parts while all of them take more than `most`, but
    /// for those around what plays.
    fn make_room(&self, most: u64) {
        let parts = parts(&self.dir);
        let mut size: u64 = parts.iter().map(|(_, size, _)| size).sum();
        let keep = self.playing.load(Ordering::Relaxed) - BEHIND;
        for (number, own, path) in parts {
            // One that's being sent can't be deleted everywhere.
            if size <= most || number >= keep || fs::remove_file(path).is_err() {
                return;
            }
            size -= own;
            self.gone.store(number + 1, Ordering::Relaxed);
        }
    }

    fn is_used(&self) -> bool {
        lock(&self.used).elapsed() < IDLE
    }

    /// How many parts there are, and whether that's all.
    fn written(&self) -> (i64, bool) {
        let list = fs::read_to_string(self.dir.join(LIST)).unwrap_or_default();
        let is_part = |line: &&str| !line.is_empty() && !line.starts_with('#');
        let count = list.lines().map(str::trim).filter(is_part).count();
        (count as i64, list.contains("#EXT-X-ENDLIST"))
    }

    /// Waits for the first part, and then a moment for more: players only
    /// look for new ones after as long as a part is.
    fn wait_ready(&self) -> Result<()> {
        let started = Instant::now();
        let mut first = None;
        while started.elapsed() < READY_WITHIN {
            let (count, is_all) = self.written();
            if count > 0 {
                let first = first.get_or_insert_with(Instant::now);
                if is_all || count >= 3 || first.elapsed() > Duration::from_millis(1500) {
                    return Ok(());
                }
            }
            if let Some(ended) = lock(&self.ended).clone() {
                return match ended {
                    _ if self.written().0 > 0 => Ok(()),
                    Some(error) => Err(Error(error)),
                    None => Err(Error::new("The video was stopped.")),
                };
            }
            thread::sleep(Duration::from_millis(100));
        }
        Err(Error::new("ffmpeg took too long to start the video."))
    }
}

/// The list with where its parts are. Players start at its beginning, not at
/// its end as they do with what's live.
fn with_address(list: &str, address: &str) -> String {
    let name = |path: &str| path.rsplit('/').next().unwrap_or("").to_owned();
    let line = |line: &str| match line.strip_prefix("#EXT-X-MAP:URI=\"") {
        Some(rest) => {
            let (path, rest) = rest.split_once('"').unwrap_or((rest, ""));
            format!("#EXT-X-MAP:URI=\"{address}{}\"{rest}\n", name(path))
        }
        None if line == "#EXTM3U" => {
            format!("{line}\n#EXT-X-START:TIME-OFFSET=0,PRECISE=YES\n")
        }
        None if line.is_empty() || line.starts_with('#') => format!("{line}\n"),
        None => format!("{address}{}\n", name(line)),
    };
    list.lines().map(line).collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn says_where_the_parts_are() {
        let list = "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-MAP:URI=\"/tmp/a/init.mp4\"\n#EXTINF:4.0,\nseg_00000.m4s\n#EXT-X-ENDLIST\n";
        let expected = "#EXTM3U\n#EXT-X-START:TIME-OFFSET=0,PRECISE=YES\n#EXT-X-VERSION:7\n#EXT-X-MAP:URI=\"/v/x/init.mp4\"\n#EXTINF:4.0,\n/v/x/seg_00000.m4s\n#EXT-X-ENDLIST\n";
        assert_eq!(with_address(list, "/v/x/"), expected);
    }

    fn state(dir: &Path) -> Arc<State> {
        Arc::new(State::new(dir.to_owned()))
    }

    #[test]
    fn deletes_the_oldest_parts() {
        let dir = tempfile::tempdir().unwrap();
        let hls = Hls::new(dir.path().join("hls"));
        let own = dir.path().join("hls/one");
        fs::create_dir_all(&own).unwrap();
        let mut list = "#EXTM3U\n".to_owned();
        for number in 0..100 {
            let name = format!("seg_{number:05}.m4s");
            fs::write(own.join(&name), [0; 10]).unwrap();
            list += &format!("#EXTINF:4.000000,\n{name}\n");
        }
        fs::write(own.join(LIST), list).unwrap();
        let state = state(&own);
        let session = Playing {
            client: "a".into(),
            state: Arc::clone(&state),
            _stop: mpsc::sync_channel(0).0,
        };
        hls.add("one".into(), session);
        hls.part("one", "seg_00080.m4s").unwrap();
        state.make_room(1000);
        assert_eq!(hls.starts_at("one"), Some(0.0));
        state.make_room(900);
        assert_eq!(hls.starts_at("one"), Some(40.0));
        assert!(hls.part("one", "seg_00009.m4s").is_none());
        // Whoever goes back there keeps what's next.
        hls.part("one", "seg_00015.m4s").unwrap();
        state.make_room(0);
        assert_eq!(hls.starts_at("one"), Some(40.0));
        hls.part("one", "seg_00080.m4s").unwrap();
        state.make_room(0);
        assert_eq!(hls.starts_at("one"), Some(80.0));
        assert!(hls.part("one", "seg_00020.m4s").is_some());
    }

    #[test]
    fn gives_only_its_parts() {
        let dir = tempfile::tempdir().unwrap();
        let hls = Hls::new(dir.path().join("hls"));
        let own = dir.path().join("hls/one");
        fs::create_dir_all(&own).unwrap();
        for name in ["init.mp4", "seg_00003.m4s", "secret"] {
            fs::write(own.join(name), "").unwrap();
        }
        let session = |client: &str| Playing {
            client: client.into(),
            state: state(&own),
            _stop: mpsc::sync_channel(0).0,
        };
        hls.add("one".into(), session("a"));
        assert!(hls.part("one", "init.mp4").is_some());
        assert!(hls.part("one", "seg_00003.m4s").is_some());
        for name in ["secret", "seg_00004.m4s", "../one/init.mp4", "seg_3.m4s"] {
            assert!(hls.part("one", name).is_none(), "{name}");
        }
        assert_eq!(
            hls.state("one").unwrap().asked_for.load(Ordering::Relaxed),
            4
        );
        assert!(hls.part("two", "init.mp4").is_none());
        // A player's next video takes the place of the one before.
        hls.add("two".into(), session("a"));
        assert!(hls.state("one").is_none());
        for n in 0..9 {
            hls.add(format!("n{n}"), session(&n.to_string()));
        }
        assert_eq!(lock(&hls.sessions).len(), MAX_SESSIONS);
        assert!(hls.state("n8").is_some());
    }
}
