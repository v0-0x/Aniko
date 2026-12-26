//! Playing videos inside the window, with libmpv.

mod ffi;
mod mpv;
mod render;
mod request;
mod session;
mod tracker;
mod tracks;

pub use render::Graphics;
pub use request::{Play, Request, prepare};
pub use session::{Outcome, Player, State};
pub use tracks::{TrackKind, TrackStore};
