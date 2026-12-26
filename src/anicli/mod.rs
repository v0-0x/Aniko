//! Watching online through the user's own `ani-cli`.

mod driver;
mod matching;
#[cfg_attr(unix, path = "shell/unix.rs")]
#[cfg_attr(windows, path = "shell/windows.rs")]
mod shell;

pub use driver::{AniCli, Elsewhere, Found, Stream, is_same_query};
pub use matching::{Mapping, save_mapping};
#[cfg(windows)]
pub use shell::find_shell;
