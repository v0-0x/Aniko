//! Playing a torrent while it downloads.

#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(not(target_os = "android"), path = "desktop.rs")]
mod system;

pub use system::{Reader, Streamer};

use super::season::{self, Season};
use crate::anilist::Media;

/// The start of the addresses mpv gets for what's played from a torrent.
pub const PROTOCOL: &str = "torrent";

/// What's wanted of a torrent.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Wanted {
    /// 0 for whatever is in it.
    pub episode: i32,
    /// The season that's of, when it's known.
    pub season: Option<i32>,
    /// How many episodes the season has, and those before it, for torrents
    /// that number them across seasons; 0 when that's not known.
    pub length: i32,
    pub before: i32,
    pub is_movie: bool,
}

impl Wanted {
    pub fn of(media: &Media, episode: i32) -> Self {
        let season = Season::of(media, "").map(|season| season.number);
        let first = season::prequel(media).filter(|_| season == Some(2));
        Self {
            episode,
            season,
            length: media.length().unwrap_or(0),
            before: first.and_then(Media::length).unwrap_or(0),
            is_movie: media.is_movie(),
        }
    }
}

/// A torrent's file that's ready to be played.
#[derive(Debug, Clone, PartialEq)]
pub struct Opened {
    /// What mpv is told to open.
    pub url: String,
    /// The file's name, and how many bytes it has.
    pub name: String,
    pub size: u64,
    /// The episodes of the season there are in the torrent.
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
