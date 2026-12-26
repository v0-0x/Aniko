//! Updating from inside Sabiko isn't there on macOS yet.

use super::Channel;
use super::release::download_release;
use crate::backend::Backend;
use crate::paths;
use crate::updates::Version;
use crate::util::{Error, Result};

pub const CHANNEL: Channel = Channel {
    tags: "macos-v",
    builds_betas: false,
    is_file: |name| name.ends_with(".zip"),
};

pub fn is_possible() -> Result<&'static str, String> {
    Err("This copy can't update itself yet: download the new version.".to_owned())
}

/// Removes what the last update left, once the version before has ended.
pub fn clean_up() {}

pub fn install(backend: &Backend, version: &Version) -> Result<()> {
    download_release(backend, version, &paths::cache_dir())?;
    Err(Error::new("Putting it in place isn't there yet."))
}
