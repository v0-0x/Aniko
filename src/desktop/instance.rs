//! Sabiko runs once for each data folder: starting it again shows the window
//! of the one that's running.

use std::fs::{File, TryLockError};
use std::path::Path;

use crate::backend::Backend;

const LOCK: &str = "running.lock";

/// This Sabiko is the one that runs, as long as this lives.
pub struct Instance {
    _lock: File,
    #[cfg(unix)]
    calls: Option<std::os::unix::net::UnixListener>,
}

impl Instance {
    /// `None` when another one runs already, which then shows its window
    /// if `opens`.
    pub fn claim(dir: &Path, opens: bool) -> std::io::Result<Option<Self>> {
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(LOCK))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                if opens {
                    call(dir);
                }
                return Ok(None);
            }
            Err(TryLockError::Error(e)) => return Err(e),
        }
        Ok(Some(Self {
            _lock: lock,
            #[cfg(unix)]
            calls: listen(dir)
                .inspect_err(|e| crate::log!("starting Sabiko again won't show its window: {e}"))
                .ok(),
        }))
    }

    /// Shows the window when Sabiko is started again.
    #[cfg(unix)]
    pub fn answer(&mut self, backend: &Backend) {
        let Some(calls) = self.calls.take() else {
            return;
        };
        let ask = backend.asker();
        std::thread::spawn(move || {
            for call in calls.incoming() {
                if call.is_ok() {
                    ask(super::Request::Open(None));
                }
            }
        });
    }

    #[cfg(not(unix))]
    pub fn answer(&mut self, _: &Backend) {}
}

#[cfg(unix)]
const SOCKET: &str = "running.sock";

#[cfg(unix)]
fn listen(dir: &Path) -> std::io::Result<std::os::unix::net::UnixListener> {
    let socket = dir.join(SOCKET);
    // One left behind: whoever listened there doesn't have the lock any more.
    match std::fs::remove_file(&socket) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    std::os::unix::net::UnixListener::bind(socket)
}

/// Asks the Sabiko that runs to show its window.
#[cfg(unix)]
fn call(dir: &Path) {
    use std::os::unix::net::UnixStream;
    use std::time::Duration;
    // It may have started just now, and not listen yet.
    for _ in 0..20 {
        if UnixStream::connect(dir.join(SOCKET)).is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    crate::log!("Sabiko runs already, but doesn't answer");
}

#[cfg(not(unix))]
fn call(_: &Path) {
    crate::log!("Sabiko runs already");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_runs() {
        let dir = tempfile::tempdir().unwrap();
        let first = Instance::claim(dir.path(), true).unwrap();
        assert!(first.is_some());
        assert!(Instance::claim(dir.path(), true).unwrap().is_none());
        drop(first);
        assert!(Instance::claim(dir.path(), true).unwrap().is_some());
    }
}
