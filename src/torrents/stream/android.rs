//! TVs and phones have little room for a torrent: a computer at home plays
//! it for them.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use super::{Opened, Status, Wanted};
use crate::player::Source;
use crate::torrents::serve::Served;
use crate::util::{Error, Result};

pub struct Streamer;

impl Streamer {
    /// Whether torrents can be played by this device itself.
    pub const IS_HERE: bool = false;

    pub fn new(_: PathBuf) -> Self {
        Self
    }

    pub fn open(&self, _: impl FnOnce() -> Result<String>, _: &Wanted) -> Result<Opened> {
        Err(Error::new("This device doesn't play torrents itself."))
    }

    pub fn reader(&self, _: &str) -> Option<Reader> {
        None
    }

    pub fn plays(&self, _: &str) -> Option<bool> {
        None
    }

    pub fn serve(self: &Arc<Self>, _: &str) -> Result<Served> {
        Err(Error::new("This device doesn't play torrents itself."))
    }

    pub fn status(&self) -> Option<Status> {
        None
    }

    pub fn stop(&self) {}
}

/// There is none.
pub enum Reader {}

impl Source for Reader {
    fn size(&self) -> u64 {
        match *self {}
    }

    fn read(&self, _: &mut [u8]) -> io::Result<usize> {
        match *self {}
    }

    fn seek(&self, _: u64) -> io::Result<u64> {
        match *self {}
    }

    fn cancel(&self) {
        match *self {}
    }
}
