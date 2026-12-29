//! Drives on Windows: which letters there are, which it knows without asking
//! the drives.

use std::collections::HashSet;
use std::io;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use windows_sys::Win32::Storage::FileSystem::GetLogicalDrives;

const LOOK_EVERY: Duration = Duration::from_secs(5);

pub struct Drives;

impl Drives {
    pub fn new() -> io::Result<Self> {
        Ok(Self)
    }

    pub fn list(&mut self) -> io::Result<HashSet<(PathBuf, String)>> {
        // SAFETY: it takes nothing.
        let letters = unsafe { GetLogicalDrives() };
        if letters == 0 {
            return Err(io::Error::last_os_error());
        }
        let is_there = |(bit, _): &(usize, char)| letters >> bit & 1 == 1;
        let letters = ('A'..='Z').enumerate().filter(is_there);
        // Where links lead is written in the second way.
        let places = letters.flat_map(|(_, l)| [format!(r"{l}:\"), format!(r"\\?\{l}:\")]);
        Ok(places.map(|place| (place.into(), String::new())).collect())
    }

    pub fn wait(&self) -> io::Result<()> {
        thread::sleep(LOOK_EVERY);
        Ok(())
    }
}
