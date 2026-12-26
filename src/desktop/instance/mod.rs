//! Sabiko runs once for each data folder: starting it again shows the window
//! of the one that's running, and hands on the video it was to open.

#[cfg_attr(unix, path = "unix.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod system;

use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use system::Calls;

use super::{Request, Wanted};
use crate::backend::Backend;

const LOCK: &str = "running.lock";

/// What Sabiko was started for: its window, maybe with a video.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Call {
    /// An absolute path.
    pub file: Option<PathBuf>,
}

/// This Sabiko is the one that runs, as long as this lives.
pub struct Instance {
    _lock: File,
    calls: Option<Calls>,
}

impl Instance {
    /// `None` when another one runs already. `call` is what to tell that one
    /// then, if anything: to show its window, maybe with a video.
    pub fn claim(dir: &Path, call: Option<Call>) -> std::io::Result<Option<Self>> {
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(LOCK))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                if let Some(call) = call {
                    send(dir, &call);
                }
                return Ok(None);
            }
            Err(TryLockError::Error(e)) => return Err(e),
        }
        Ok(Some(Self {
            _lock: lock,
            calls: Calls::listen(dir)
                .inspect_err(|e| crate::log!("starting Sabiko again won't show its window: {e}"))
                .ok(),
        }))
    }

    /// Shows the window when Sabiko is started again.
    pub fn answer(&mut self, backend: &Backend) {
        let Some(calls) = self.calls.take() else {
            return;
        };
        let ask = backend.asker();
        thread::spawn(move || {
            loop {
                match receive(&calls) {
                    Ok(call) => ask(Request::Open(call.file.map(Wanted::File))),
                    Err(e) => {
                        crate::log!("what Sabiko was started with couldn't be read: {e}");
                        thread::sleep(Duration::from_secs(1));
                    }
                }
            }
        });
    }
}

/// Waits for the next Sabiko that's started.
fn receive(calls: &Calls) -> std::io::Result<Call> {
    let path = PathBuf::from(calls.next()?);
    Ok(Call {
        file: path.is_absolute().then_some(path),
    })
}

/// Tells the Sabiko that runs.
fn send(dir: &Path, call: &Call) {
    let path = call.file.as_deref().unwrap_or(Path::new(""));
    let mut trouble = None;
    // It may have started just now, and not listen yet.
    for _ in 0..20 {
        match system::call(dir, path.as_os_str()) {
            Ok(()) => return,
            Err(e) => trouble = Some(e),
        }
        thread::sleep(Duration::from_millis(100));
    }
    if let Some(e) = trouble {
        crate::log!("Sabiko runs already, but doesn't answer: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn handed_on(dir: &Path, calls: &Calls, call: &Call) -> Call {
        thread::scope(|scope| {
            scope.spawn(|| send(dir, call));
            receive(calls).unwrap()
        })
    }

    #[test]
    fn only_one_runs() {
        let dir = tempfile::tempdir().unwrap();
        let first = Instance::claim(dir.path(), None).unwrap();
        assert!(first.is_some());
        assert!(Instance::claim(dir.path(), None).unwrap().is_none());
        drop(first);
        assert!(Instance::claim(dir.path(), None).unwrap().is_some());
    }

    #[test]
    fn hands_on_what_it_was_started_with() {
        let dir = tempfile::tempdir().unwrap();
        let calls = &Calls::listen(dir.path()).unwrap();
        let video = dir.path().join("Frieren 01.mkv");
        for file in [None, Some(video)] {
            let call = Call { file };
            assert_eq!(handed_on(dir.path(), calls, &call), call);
        }
        // One that isn't absolute could be anywhere.
        let call = Call {
            file: Some("01.mkv".into()),
        };
        assert_eq!(handed_on(dir.path(), calls, &call), Call::default());
    }
}
