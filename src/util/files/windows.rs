//! Files on Windows.

use std::fs::{Metadata, OpenOptions};
use std::io::Result;
use std::mem;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::ptr;
use std::time::SystemTime;

use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_HIDDEN, FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_INFO, FileIdInfo,
    GetDiskFreeSpaceExW, GetDriveTypeW, GetFileInformationByHandleEx, GetVolumeInformationW,
    GetVolumePathNameW, SetFileAttributesW,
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

/// Drives have letters, which tell them apart.
pub fn device(_: &Metadata) -> u64 {
    0
}

pub fn time_of_change(folder: &Metadata) -> Option<SystemTime> {
    folder.modified().ok()
}

/// Whether the drive a folder is on notes when something in the folder comes,
/// goes or is renamed. FAT and exFAT don't, and who knows what a drive in the
/// network really is.
pub fn dates_folders(folder: &Path) -> bool {
    /// `DRIVE_REMOTE`, which is with things that aren't needed here otherwise.
    const IN_NETWORK: u32 = 4;
    let folder = wide(folder);
    let mut drive = vec![0; folder.len().max(4) + 1];
    let mut system = [0; 32];
    // SAFETY: strings that end in a zero, and room for as much as said.
    let is_known = unsafe {
        GetVolumePathNameW(folder.as_ptr(), drive.as_mut_ptr(), drive.len() as u32) != 0
            && GetDriveTypeW(drive.as_ptr()) != IN_NETWORK
            && GetVolumeInformationW(
                drive.as_ptr(),
                ptr::null_mut(),
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                system.as_mut_ptr(),
                system.len() as u32,
            ) != 0
    };
    let name = String::from_utf16_lossy(&system);
    is_known && ["NTFS", "ReFS"].contains(&name.trim_end_matches('\0'))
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
