//! Watching online through the user's own `ani-cli`.

mod driver;
mod matching;

pub use driver::AniCli;
pub use matching::{Mapping, Matched, save_mapping};
