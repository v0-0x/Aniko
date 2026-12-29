//! What's there of a video while it's downloaded: in a hidden folder next to
//! where it goes, which scans skip. It stays when the download is cut off,
//! for the next attempt.

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use crate::util::{Result, files};

/// The start of the folders' names. What else there is of it is the
/// download's id.
const NAME: &str = ".sabiko-download-";

/// The folder of a download that goes to `dir`.
pub fn folder(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{NAME}{id}"))
}

pub fn create(folder: &Path) -> Result<()> {
    fs::create_dir_all(folder)?;
    files::hide(folder);
    Ok(())
}

/// Deletes a download's folder, if that's what it is.
pub fn delete(folder: &Path) {
    let name = folder.file_name().unwrap_or_default().to_string_lossy();
    if !name.starts_with(NAME) {
        return;
    }
    if let Err(e) = fs::remove_dir_all(folder)
        && e.kind() != ErrorKind::NotFound
    {
        crate::log!("{}: {e}", folder.display());
    }
}

/// Deletes what's in it: it's of another video.
pub fn empty(folder: &Path) -> Result<()> {
    fs::remove_dir_all(folder)?;
    create(folder)
}

/// Writes a file so that it's there as a whole or not at all, even if the
/// power fails.
pub fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut new = path.as_os_str().to_owned();
    new.push(".new");
    let mut file = File::create(&new)?;
    file.write_all(bytes)?;
    file.sync_data()?;
    drop(file);
    Ok(fs::rename(&new, path)?)
}
