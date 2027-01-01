//! What there is to play, and playing it with mpv.

pub mod outside;
mod recovery;
mod request;
mod source;
pub mod tracker;
pub mod tracks;
#[cfg(not(target_os = "android"))]
mod window;

pub use recovery::{Cause, Recovery, Remedy, Stop};
pub use request::{Next, Once, Play, Request, TorrentPlay, prepare};
pub use source::Source;
#[cfg(not(target_os = "android"))]
pub use tracks::language_name;
pub use tracks::{TrackKind, TrackStore, delay_key, dual_audio};
#[cfg(not(target_os = "android"))]
pub use window::*;
