//! Sabiko runs once for each data folder: starting it again shows the window
//! of the one that's running, and hands on the video it was to open.

#[cfg_attr(unix, path = "unix.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod system;

use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};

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
                    system::call(dir, &call);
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
        std::thread::spawn(move || {
            calls.answer(|call| ask(Request::Open(call.file.map(Wanted::File))));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_runs() {
        let dir = tempfile::tempdir().unwrap();
        let first = Instance::claim(dir.path(), None).unwrap();
        assert!(first.is_some());
        assert!(Instance::claim(dir.path(), None).unwrap().is_none());
        drop(first);
        assert!(Instance::claim(dir.path(), None).unwrap().is_some());
    }
}
