//! A new version as a file of its release.

use std::path::{Path, PathBuf};

use super::download;
use crate::backend::Backend;
use crate::updates::Version;
use crate::updates::github::GitHub;
use crate::util::{Error, Result, checksum};

/// Downloads a new version's file into a folder, and makes sure that it's the
/// one GitHub has.
pub fn download_release(backend: &Backend, version: &Version, dir: &Path) -> Result<PathBuf> {
    let missing = || Error::new("The new version has no file for this system.");
    let asset = version.file.as_ref().ok_or_else(missing)?;
    let to = dir.join("download");
    download(backend, &to, || GitHub::new().file(asset))?;
    checksum::check(&to, asset.size, asset.digest.as_deref())?;
    Ok(to)
}
