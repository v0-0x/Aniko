//! Playing videos inside the window, with libmpv.

mod ffi;
mod mpv;
pub mod outside;
mod preview;
mod render;
mod request;
mod session;
mod source;
pub mod tracker;
pub mod tracks;

pub use preview::Previews;
pub use render::Graphics;
pub use request::{Next, Once, Play, Request, TorrentPlay, prepare};
pub use session::{Outcome, Player, State, delay_key};
pub use source::Source;
pub use tracks::{TrackKind, TrackStore, dual_audio};
