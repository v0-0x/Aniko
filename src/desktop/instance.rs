//! Sabiko runs once for each data folder: starting it again shows the window
//! of the one that's running, and hands on the video it was to open.

use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::{
    ffi::OsString,
    io::{Read, Write},
    os::unix::ffi::{OsStrExt, OsStringExt},
    os::unix::net::UnixStream,
    time::Duration,
};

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
    #[cfg(unix)]
    calls: Option<std::os::unix::net::UnixListener>,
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
                let Ok(call) = call else {
                    continue;
                };
                match receive(call) {
                    Ok(call) => ask(Request::Open(call.file.map(Wanted::File))),
                    Err(e) => crate::log!("what Sabiko was started with couldn't be read: {e}"),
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

/// Whoever calls may take this long to say what for.
#[cfg(unix)]
const PATIENCE: Duration = Duration::from_secs(2);

/// Paths aren't longer than this, in bytes.
#[cfg(unix)]
const LONGEST: u64 = 8 * 1024;

#[cfg(unix)]
fn receive(call: UnixStream) -> std::io::Result<Call> {
    call.set_read_timeout(Some(PATIENCE))?;
    let mut path = Vec::new();
    call.take(LONGEST).read_to_end(&mut path)?;
    let path = PathBuf::from(OsString::from_vec(path));
    Ok(Call {
        file: path.is_absolute().then_some(path),
    })
}

/// Tells the Sabiko that runs.
#[cfg(unix)]
fn send(dir: &Path, call: &Call) {
    let path = call.file.as_deref().unwrap_or(Path::new(""));
    // It may have started just now, and not listen yet.
    for _ in 0..20 {
        if let Ok(mut running) = UnixStream::connect(dir.join(SOCKET)) {
            if let Err(e) = running.write_all(path.as_os_str().as_bytes()) {
                crate::log!("Sabiko runs already, but doesn't listen: {e}");
            }
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    crate::log!("Sabiko runs already, but doesn't answer");
}

#[cfg(not(unix))]
fn send(_: &Path, _: &Call) {
    crate::log!("Sabiko runs already");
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

    #[cfg(unix)]
    #[test]
    fn hands_on_what_it_was_started_with() {
        let dir = tempfile::tempdir().unwrap();
        let calls = listen(dir.path()).unwrap();
        for file in [None, Some(PathBuf::from("/videos/Frieren 01.mkv"))] {
            let call = Call { file };
            send(dir.path(), &call);
            assert_eq!(receive(calls.accept().unwrap().0).unwrap(), call);
        }
        // One that isn't absolute could be anywhere.
        let call = Call {
            file: Some("01.mkv".into()),
        };
        send(dir.path(), &call);
        assert_eq!(receive(calls.accept().unwrap().0).unwrap(), Call::default());
    }
}
