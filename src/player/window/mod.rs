//! Playing inside Sabiko's window, with libmpv.

mod ffi;
mod look;
mod mpv;
mod picture;
mod preview;
mod render;
mod session;
mod source;

pub use preview::Previews;
pub use render::Graphics;
#[cfg(test)]
pub use session::Chapter;
pub use session::{Fit, Outcome, Player, State};
