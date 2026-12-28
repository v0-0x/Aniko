//! Files on Windows.

use std::fs::OpenOptions;
use std::io::Result;
use std::mem;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::ptr;

use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_HIDDEN, FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_INFO, FileIdInfo,
    GetDiskFreeSpaceExW, GetFileInformationByHandleEx, SetFileAttributesW,
};

use crate::util::windows::{check, wide};

/// What tells a file from all others.
pub fn identity(path: &Path) -> Result<(u64, [u8; 16])> {
    let mut options = OpenOptions::new();
    // Nothing of it is read. The flag allows folders.
    options
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
    let file = options.open(path)?;
    // SAFETY: an open handle, and room of the size that's said.
    unsafe {
        let mut id: FILE_ID_INFO = mem::zeroed();
        check(GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            (&raw mut id).cast(),
            size_of_val(&id) as u32,
        ))?;
        Ok((id.VolumeSerialNumber, id.FileId.Identifier))
    }
}

/// The size of the drive a folder is on, and what's free, in bytes.
pub fn space(folder: &Path) -> Option<(u64, u64)> {
    let (mut free, mut size) = (0, 0);
    let folder = wide(folder);
    // SAFETY: a string that ends in a zero, and room for the numbers.
    let done = unsafe {
        GetDiskFreeSpaceExW(
            folder.as_ptr(),
            &raw mut free,
            &raw mut size,
            ptr::null_mut(),
        )
    };
    check(done).ok()?;
    (size > 0).then_some((size, free))
}

/// Drives have letters. One in a folder instead can't be read once it's gone,
/// which tells as much.
pub fn is_mounted(_: &Path, _: &Path) -> bool {
    false
}

/// Hides a folder in Explorer.
pub fn hide(folder: &Path) {
    let folder = wide(folder);
    // SAFETY: a string that ends in a zero.
    let done = unsafe { SetFileAttributesW(folder.as_ptr(), FILE_ATTRIBUTE_HIDDEN) };
    if let Err(e) = check(done) {
        crate::log!("a folder couldn't be hidden: {e}");
    }
}
