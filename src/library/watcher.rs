//! Notices files coming and going in the library folders.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};

use super::scanner::Walk;
use crate::settings::LibrarySettings;

/// Changes come in bursts (a download being written, a folder moved in): a
/// scan starts once they've stopped for this long.
const SETTLE: Duration = Duration::from_secs(4);

/// Watches the library folders until dropped.
pub struct Watcher {
    /// Holds the channel's only sender: dropping it ends the thread.
    _watcher: Option<RecommendedWatcher>,
}

impl Watcher {
    /// Calls `changed`, on a thread of its own, after the folders have.
    pub fn start(settings: &LibrarySettings, changed: impl Fn() + Send + 'static) -> Self {
        let (sender, receiver) = mpsc::channel();
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            if event.is_ok_and(|e| is_change(e.kind)) {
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
            for dir in &walk.dirs {
                let _ = watcher.watch(dir, RecursiveMode::NonRecursive);
            }
            watcher
        });
        thread::spawn(move || report(&receiver, changed));
        Self { _watcher: watcher }
    }
}

fn is_change(kind: EventKind) -> bool {
    !matches!(
        kind,
        EventKind::Access(_) | EventKind::Any | EventKind::Other
    )
}

fn report(events: &Receiver<()>, changed: impl Fn()) {
    while events.recv().is_ok() {
        loop {
            match events.recv_timeout(SETTLE) {
                Ok(()) => {}
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        changed();
    }
}
