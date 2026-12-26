//! Notifications aren't there on macOS yet.

use std::io;

pub fn show(_: &str, _: &str, _: impl FnOnce() + Send + 'static) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}
