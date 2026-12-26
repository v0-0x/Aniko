//! Downloads the new app. The one that's running then has Android install it,
//! which asks first.

use std::fs;
use std::path::PathBuf;

use super::release::download_release;
use super::{Channel, step};
use crate::backend::Backend;
use crate::paths;
use crate::updates::{Stage, Version};
use crate::util::Result;

pub const CHANNEL: Channel = Channel {
    tags: "android-v",
    builds_betas: false,
    is_file: |name| name.ends_with(".apk"),
};

pub fn is_possible() -> Result<&'static str, String> {
    Ok("Android asks before it installs the new version.")
}

fn dir() -> PathBuf {
    paths::data_dir().join("update")
}

/// The app that was downloaded, if one was.
pub fn downloaded() -> Option<PathBuf> {
    Some(dir().join("Sabiko.apk")).filter(|file| file.is_file())
}

/// Removes what the last update left.
pub fn clean_up() {
    let _ = fs::remove_dir_all(dir());
}

pub fn install(backend: &Backend, version: &Version) -> Result<()> {
    clean_up();
    fs::create_dir_all(dir())?;
    let file = download_release(backend, version, &dir())?;
    fs::rename(file, dir().join("Sabiko.apk"))?;
    let text = "Android asks before it installs the new version.";
    step(backend, Stage::Ready, None, text);
    Ok(())
}
