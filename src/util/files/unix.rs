//! Files on Linux and macOS.

use std::ffi::CString;
use std::fs::{self, Metadata};
use std::io::Result;
use std::mem::MaybeUninit;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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

/// What tells the drive something is on from the others that are there now.
pub fn device(file: &Metadata) -> u64 {
    file.dev()
}

/// This one can't be set by programs, unlike when it was written.
pub fn time_of_change(folder: &Metadata) -> Option<SystemTime> {
    let seconds = u64::try_from(folder.ctime()).ok()?;
    UNIX_EPOCH.checked_add(Duration::new(seconds, folder.ctime_nsec() as u32))
}

/// Whether the drive a folder is on notes when something in the folder comes,
/// goes or is renamed. FAT doesn't for its first folder; and what's joined from
/// several drives, or comes from another computer, may be like that too.
pub fn dates_folders(folder: &Path) -> bool {
    let Ok(folder) = CString::new(folder.as_os_str().as_bytes()) else {
        return false;
    };
    let mut stats = MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: the path ends in a zero, and `stats` is only read when the call
    // says that it was filled in.
    let stats = unsafe {
        if libc::statfs(folder.as_ptr(), stats.as_mut_ptr()) != 0 {
            return false;
        }
        stats.assume_init()
    };
    is_dating(&stats)
}

#[cfg(target_os = "macos")]
fn is_dating(drive: &libc::statfs) -> bool {
    let name = drive.f_fstypename.iter().take_while(|c| **c != 0);
    let name: Vec<u8> = name.map(|c| *c as u8).collect();
    matches!(name.as_slice(), b"apfs" | b"hfs")
}

#[cfg(not(target_os = "macos"))]
fn is_dating(drive: &libc::statfs) -> bool {
    const EXT: i128 = 0xef53;
    const BTRFS: i128 = 0x9123_683e;
    const XFS: i128 = 0x5846_5342;
    const F2FS: i128 = 0xf2f5_2010;
    const ZFS: i128 = 0x2fc1_2fc1;
    const BCACHEFS: i128 = 0xca45_1a4e;
    const JFS: i128 = 0x3153_464a;
    const NTFS: i128 = 0x7366_746e;
    const TMPFS: i128 = 0x0102_1994;
    const OVERLAY: i128 = 0x794c_7630;
    // Its sign and size aren't the same on all processors.
    let kind = i128::from(drive.f_type) & 0xffff_ffff;
    [
        EXT, BTRFS, XFS, F2FS, ZFS, BCACHEFS, JFS, NTFS, TMPFS, OVERLAY,
    ]
    .contains(&kind)
}

/// The dot at the start of its name does that.
pub fn hide(_: &Path) {}
