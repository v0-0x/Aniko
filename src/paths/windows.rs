//! Where files go on Windows.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::ptr;

use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::UI::Shell::{FOLDERID_Pictures, SHGetKnownFolderPath};

use super::{env_dir, home};

/// Where a program called that keeps its data.
pub fn data(program: &str) -> PathBuf {
    env_dir("APPDATA")
        .unwrap_or_else(|| home().join(r"AppData\Roaming"))
        .join(program)
}

/// What stays on this computer, also for users whose data follows them.
pub fn cache() -> PathBuf {
    env_dir("LOCALAPPDATA")
        .unwrap_or_else(|| home().join(r"AppData\Local"))
        .join("Sabiko")
}

/// As the user has it: it can be on another drive, or in OneDrive.
pub fn pictures() -> PathBuf {
    let mut found = ptr::null_mut();
    // SAFETY: on success `found` is a string that ends in a zero; it's copied,
    // then freed the way it has to be, which also takes null.
    let path = unsafe {
        let failed = SHGetKnownFolderPath(
            &raw const FOLDERID_Pictures,
            0,
            ptr::null_mut(),
            &raw mut found,
        );
        let path = (failed == 0 && !found.is_null()).then(|| {
            let length = (0..).take_while(|i| *found.add(*i) != 0).count();
            OsString::from_wide(std::slice::from_raw_parts(found, length))
        });
        CoTaskMemFree(found.cast());
        path
    };
    path.map_or_else(|| home().join("Pictures"), PathBuf::from)
}
