//! Watching online through the user's own `ani-cli`.

mod driver;
mod matching;

pub use driver::{AniCli, Elsewhere, Found, Stream, is_same_query};
pub use matching::{Mapping, save_mapping};
