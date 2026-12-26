//! Calling the Sabiko that runs through a socket next to its data.

use std::io::{ErrorKind, Result};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::time::Duration;
use std::{fs, thread};

const SOCKET: &str = "running.sock";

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
    pub fn answer(self, on_call: impl Fn()) {
        for call in self.0.incoming() {
            if call.is_ok() {
                on_call();
            }
        }
    }
}

/// Asks the Sabiko that runs to show its window.
pub fn call(dir: &Path) {
    // It may have started just now, and not listen yet.
    for _ in 0..20 {
        if UnixStream::connect(dir.join(SOCKET)).is_ok() {
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
    crate::log!("Sabiko runs already, but doesn't answer");
}
