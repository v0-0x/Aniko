//! Notices files coming and going in the library folders.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};

use super::scanner::Walk;
use crate::settings::LibrarySettings;

/// Changes come in bursts (a download being written, a folder moved in): a
/// scan starts once they've stopped for this long.
const SETTLE: Duration = Duration::from_secs(4);

/// How long to wait for them to stop: a long download never does.
const PATIENCE: Duration = Duration::from_secs(60);

/// Watches the library folders until dropped.
pub struct Watcher {
    /// Holds the channel's only sender: dropping it ends the thread.
    _watcher: Option<RecommendedWatcher>,
}

impl Watcher {
    /// Calls `changed`, on a thread of its own, after the folders have.
    pub fn start(settings: &LibrarySettings, changed: impl Fn() + Send + 'static) -> Self {
        let (sender, receiver) = mpsc::channel();
        let roots = settings.folders.clone();
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            let shows = |event: &notify::Event| {
                event.paths.is_empty() || event.paths.iter().any(|path| !is_hidden(path, &roots))
            };
            if event.is_ok_and(|e| is_change(e.kind) && shows(&e)) {
                let _ = sender.send(());
            }
        });
        let watcher = watcher.ok().map(|mut watcher| {
            let mut walk = Walk::default();
            for root in &settings.folders {
                walk.add_dir(root, &settings.ignore_patterns);
            }
            // One by one rather than recursively, as the scanner goes: links
            // are followed and ignored folders aren't. The changes a new
            // folder brings start a scan, and that a new watcher.
            // macOS only watches so many, but all that's in them as easily.
            let is_whole = cfg!(target_os = "macos");
            let mode = if is_whole {
                RecursiveMode::Recursive
            } else {
                RecursiveMode::NonRecursive
            };
            for dir in &walk.dirs {
                if !is_whole || settings.folders.contains(dir) || dir.is_symlink() {
                    let _ = watcher.watch(dir, mode);
                }
            }
            watcher
        });
        thread::spawn(move || report(&receiver, SETTLE, PATIENCE, changed));
        Self { _watcher: watcher }
    }
}

/// Whether scans skip it for a dot at the start of its name, or a folder's.
fn is_hidden(path: &Path, roots: &[PathBuf]) -> bool {
    let below = roots.iter().find_map(|root| path.strip_prefix(root).ok());
    let mut names = below.unwrap_or(path).iter();
    names.any(|name| name.as_encoded_bytes().starts_with(b"."))
}

fn is_change(kind: EventKind) -> bool {
    !matches!(
        kind,
        EventKind::Access(_) | EventKind::Any | EventKind::Other
    )
}

fn report(events: &Receiver<()>, settle: Duration, patience: Duration, changed: impl Fn()) {
    while events.recv().is_ok() {
        let first = Instant::now();
        while first.elapsed() < patience {
            match events.recv_timeout(settle) {
                Ok(()) => {}
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        changed();
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn notices_new_files() {
        let dir = tempfile::tempdir().unwrap();
        let show = dir.path().join("Show");
        fs::create_dir(&show).unwrap();
        let settings = LibrarySettings {
            folders: vec![dir.path().to_owned()],
            ..LibrarySettings::default()
        };
        let (sender, changes) = mpsc::channel();
        let _watcher = Watcher::start(&settings, move || _ = sender.send(()));
        fs::write(show.join("1.mkv"), "x").unwrap();
        assert!(changes.recv_timeout(SETTLE * 4).is_ok());
    }

    #[test]
    fn doesnt_wait_forever_for_changes_to_stop() {
        let (sender, events) = mpsc::channel();
        let (said, changes) = mpsc::channel();
        let millis = Duration::from_millis;
        thread::spawn(move || report(&events, millis(500), millis(200), || _ = said.send(())));
        let started = Instant::now();
        while changes.try_recv().is_err() {
            assert!(started.elapsed() < Duration::from_secs(20));
            sender.send(()).unwrap();
            thread::sleep(millis(20));
        }
    }

    #[test]
    fn knows_what_is_hidden_in_the_library() {
        let roots = [PathBuf::from("/a/.anime")];
        let is_hidden = |path| is_hidden(Path::new(path), &roots);
        assert!(is_hidden("/a/.anime/Show/.sabiko-download-1/1.mp4"));
        assert!(!is_hidden("/a/.anime/Show/1.mp4"));
    }
}
