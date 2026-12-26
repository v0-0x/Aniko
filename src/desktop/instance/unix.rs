//! Calling the Sabiko that runs through a socket next to its data.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{ErrorKind, Read, Result, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::time::Duration;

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

    /// Waits for a call, and returns what it says.
    pub fn next(&self) -> Result<OsString> {
        let (call, _) = self.0.accept()?;
        match call.set_read_timeout(Some(PATIENCE)) {
            // What macOS says when all was said already.
            Err(e) if e.kind() != ErrorKind::InvalidInput => return Err(e),
            _ => {}
        }
        let mut said = Vec::new();
        call.take(LONGEST).read_to_end(&mut said)?;
        Ok(OsString::from_vec(said))
    }
}

/// Says something to the Sabiko that runs.
pub fn call(dir: &Path, text: &OsStr) -> Result<()> {
    UnixStream::connect(dir.join(SOCKET))?.write_all(text.as_bytes())
}
