//! Watching online through the user's own `ani-cli`.

mod driver;
mod matching;

pub use driver::{AniCli, Found, Stream};
pub use matching::{Mapping, Matched, load_mapping, save_mapping};
