//! Pictures from the internet: fetched once, and kept on the disk.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::util::Result;

/// The address of a picture that's a file here.
pub fn file_url(path: &Path) -> String {
    format!("{FILE}{}", path.display())
}

pub const FILE: &str = "file://";

/// The address of a picture that an extension gave, which only leads to the
/// internet.
pub fn extension_url(url: &str) -> String {
    format!("{EXTENSION}{url}")
}

pub const EXTENSION: &str = "extension:";

/// A picture that's kept in `dir`, fetched the first time.
pub fn kept(dir: &Path, url: &str, fetch: impl FnOnce() -> Result<Vec<u8>>) -> Result<Vec<u8>> {
    kept_at(&path(dir, url), fetch)
}

/// Where one is kept.
pub fn path(dir: &Path, url: &str) -> PathBuf {
    dir.join(file_name(url))
}

/// The same for one that has a place already.
pub fn kept_at(path: &Path, fetch: impl FnOnce() -> Result<Vec<u8>>) -> Result<Vec<u8>> {
    if let Ok(bytes) = fs::read(path) {
        return Ok(bytes);
    }
    let bytes = fetch()?;
    store(path, &bytes);
    Ok(bytes)
}

/// Keeps a download. Moved in place when complete, for other threads (and the
/// next start) to never see half of it.
fn store(path: &Path, bytes: &[u8]) {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let temporary = path.with_extension(COUNT.fetch_add(1, Ordering::Relaxed).to_string());
    let stored = fs::write(&temporary, bytes).and_then(|()| fs::rename(&temporary, path));
    if let Err(e) = stored {
        crate::log!("image cache: {e}");
    }
}

/// A file name for an address: its FNV-1a hash, which unlike the standard
/// library's is the same in every version.
fn file_name(url: &str) -> String {
    let hash = url.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_files_the_same_every_time() {
        assert_eq!(file_name("a"), "af63dc4c8601ec8c");
    }
}
