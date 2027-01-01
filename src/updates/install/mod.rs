//! Putting a new version in the place of this one.

#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod system;
#[cfg(any(windows, target_os = "macos"))]
mod unpack;

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use ureq::Body;
use ureq::http::Response;

pub use system::{CHANNEL, clean_up, install, is_possible};

use super::github::{Failure, GitHub};
use super::{Stage, Version, change};
use crate::backend::Backend;
use crate::util::format::file_size;
use crate::util::{Error, Result, checksum};

/// Where this system's new versions are.
pub struct Channel {
    /// What the tags of its releases have before their number.
    pub tags: &'static str,
    /// Which file of a release is the one to download.
    pub is_file: fn(&str) -> bool,
}

/// Says how far it is.
fn step(backend: &Backend, stage: Stage, progress: Option<f32>, message: impl Into<String>) {
    let message = message.into();
    change(backend, |status| {
        status.stage = stage;
        status.progress = progress;
        status.message = message;
    });
}

/// Downloads a new version's file into a folder, and makes sure that it's the
/// one GitHub has.
fn download_release(backend: &Backend, version: &Version, dir: &Path) -> Result<PathBuf> {
    let missing = || Error::new("The new version has no file for this system.");
    let asset = version.file.as_ref().ok_or_else(missing)?;
    let to = dir.join("download");
    download(backend, &to, || GitHub::new().file(asset))?;
    checksum::check(&to, asset.size, asset.digest.as_deref())?;
    Ok(to)
}

fn download(
    backend: &Backend,
    to: &Path,
    ask: impl FnOnce() -> Result<Response<Body>, Failure>,
) -> Result<()> {
    let couldnt = |e: String| Error(format!("The new version couldn't be downloaded. {e}"));
    let mut response = ask().map_err(|e| couldnt(e.explain().0))?;
    let size = response.body().content_length();
    let mut body = response.body_mut().as_reader();
    let mut file = File::create(to)?;
    let mut buffer = vec![0; 256 << 10];
    let mut done = 0;
    loop {
        let read = body.read(&mut buffer).map_err(|e| couldnt(e.to_string()))?;
        if read == 0 {
            return Ok(());
        }
        file.write_all(&buffer[..read])?;
        done += read as u64;
        let progress = size.map(|size| done as f32 / size.max(1) as f32);
        let message = format!("Downloading… {}", file_size(done.cast_signed()));
        step(backend, Stage::Downloading, progress, message);
    }
}
