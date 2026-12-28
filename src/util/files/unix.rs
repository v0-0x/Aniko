//! Files on Linux and macOS.

use std::ffi::CString;
use std::fs;
use std::io::Result;
use std::mem::MaybeUninit;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

/// What tells a file from all others.
pub fn identity(path: &Path) -> Result<(u64, u64)> {
    fs::metadata(path).map(|file| (file.dev(), file.ino()))
}

/// The size of the drive a folder is on, and what's free, in bytes.
pub fn space(folder: &Path) -> Option<(u64, u64)> {
    let folder = CString::new(folder.as_os_str().as_bytes()).ok()?;
    let mut stats = MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: the path ends in a zero, and `stats` is only read when the call
    // says that it was filled in.
    let stats = unsafe {
        if libc::statvfs(folder.as_ptr(), stats.as_mut_ptr()) != 0 {
            return None;
        }
        stats.assume_init()
    };
    let block = stats.f_frsize as u64;
    let bytes = (stats.f_blocks as u64 * block, stats.f_bavail as u64 * block);
    (bytes.0 > 0).then_some(bytes)
}

/// Whether another drive begins in a folder than the one its parent is on.
pub fn is_mounted(folder: &Path, parent: &Path) -> bool {
    let drive = |path| fs::metadata(path).map(|folder| folder.dev());
    matches!((drive(folder), drive(parent)), (Ok(a), Ok(b)) if a != b)
}

/// The dot at the start of its name does that.
pub fn hide(_: &Path) {}
