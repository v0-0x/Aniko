//! Sockets that are files.

use std::io::Result;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub type Socket = std::os::unix::net::UnixStream;

/// Where a program that Sabiko starts can listen, with a folder only it uses.
pub fn address(dir: &Path) -> PathBuf {
    dir.join("socket")
}

/// Connects to a program that listens. Reading and writing fail after waiting
/// for longer than `patience`.
pub fn connect(address: &Path, patience: Option<Duration>) -> Result<Socket> {
    let socket = Socket::connect(address)?;
    socket.set_read_timeout(patience)?;
    socket.set_write_timeout(patience)?;
    Ok(socket)
}
