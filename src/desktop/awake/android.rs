//! The app keeps the screen on by itself.

use std::io;

pub struct Kept;

impl Kept {
    pub fn start() -> io::Result<Self> {
        Ok(Self)
    }
}
