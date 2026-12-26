//! Playing videos inside the window, with libmpv.

mod ffi;
mod look;
mod mpv;
pub mod outside;
mod picture;
mod preview;
mod recovery;
mod render;
mod request;
mod session;
mod source;
pub mod tracker;
pub mod tracks;

pub use preview::Previews;
pub use recovery::{Cause, Recovery, Remedy, Stop};
pub use render::Graphics;
pub use request::{Next, Once, Play, Request, TorrentPlay, prepare};
#[cfg(test)]
pub use session::Chapter;
pub use session::{Fit, Outcome, Player, State, delay_key};
pub use source::Source;
pub use tracks::{TrackKind, TrackStore, dual_audio};
