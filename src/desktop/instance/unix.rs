//! Calling the Sabiko that runs through a socket next to its data.

use std::ffi::OsString;
use std::io::{ErrorKind, Read, Result, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, thread};

use super::Call;

const SOCKET: &str = "running.sock";

/// Whoever calls may take this long to say what for.
const PATIENCE: Duration = Duration::from_secs(2);

/// Paths aren't longer than this, in bytes.
const LONGEST: u64 = 8 * 1024;

pub struct Calls(UnixListener);

impl Calls {
    pub fn listen(dir: &Path) -> Result<Self> {
        let socket = dir.join(SOCKET);
        // One left behind: whoever listened there doesn't have the lock any more.
        match fs::remove_file(&socket) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        UnixListener::bind(socket).map(Self)
    }

    /// Does `on_call` for each, for as long as Sabiko runs.
    pub fn answer(self, on_call: impl Fn(Call)) {
        for call in self.0.incoming() {
            match call.and_then(receive) {
                Ok(call) => on_call(call),
                Err(e) => crate::log!("what Sabiko was started with couldn't be read: {e}"),
            }
        }
    }
}

fn receive(call: UnixStream) -> Result<Call> {
    call.set_read_timeout(Some(PATIENCE))?;
    let mut path = Vec::new();
    call.take(LONGEST).read_to_end(&mut path)?;
    let path = PathBuf::from(OsString::from_vec(path));
    Ok(Call {
        file: path.is_absolute().then_some(path),
    })
}

/// Tells the Sabiko that runs.
pub fn call(dir: &Path, call: &Call) {
    let path = call.file.as_deref().unwrap_or(Path::new(""));
    // It may have started just now, and not listen yet.
    for _ in 0..20 {
        if let Ok(mut running) = UnixStream::connect(dir.join(SOCKET)) {
            if let Err(e) = running.write_all(path.as_os_str().as_bytes()) {
                crate::log!("Sabiko runs already, but doesn't listen: {e}");
            }
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
    crate::log!("Sabiko runs already, but doesn't answer");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hands_on_what_it_was_started_with() {
        let dir = tempfile::tempdir().unwrap();
        let calls = Calls::listen(dir.path()).unwrap().0;
        for file in [None, Some(PathBuf::from("/videos/Frieren 01.mkv"))] {
            let call = Call { file };
            super::call(dir.path(), &call);
            assert_eq!(receive(calls.accept().unwrap().0).unwrap(), call);
        }
        // One that isn't absolute could be anywhere.
        let call = Call {
            file: Some("01.mkv".into()),
        };
        super::call(dir.path(), &call);
        assert_eq!(receive(calls.accept().unwrap().0).unwrap(), Call::default());
    }
}
