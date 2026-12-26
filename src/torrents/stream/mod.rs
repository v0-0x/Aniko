//! Playing a torrent while it downloads.

#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(not(target_os = "android"), path = "desktop.rs")]
mod system;

pub use system::{Reader, Streamer};

/// The start of the addresses mpv gets for what's played from a torrent.
pub const PROTOCOL: &str = "torrent";

/// A torrent's file that's ready to be played.
#[derive(Debug, Clone, PartialEq)]
pub struct Opened {
    /// What mpv is told to open.
    pub url: String,
    /// The file's name, and how many bytes it has.
    pub name: String,
    pub size: u64,
    /// The episodes there are in the torrent.
    pub episodes: Vec<i32>,
}

/// How the torrent that's played is doing.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Status {
    /// How much of the file is here, 0 to 1.
    pub progress: f32,
    /// Bytes per second.
    pub speed: u64,
    pub peers: usize,
}
