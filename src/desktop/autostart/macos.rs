//! Starting with the computer isn't there on macOS yet.

use std::io;

pub fn is_on() -> bool {
    false
}

pub fn set(_: bool) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}
