//! Keeping the screen on isn't there on macOS yet.

use std::io;

/// The screen stays on as long as this lives.
pub struct Kept;

impl Kept {
    pub fn start() -> io::Result<Self> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
