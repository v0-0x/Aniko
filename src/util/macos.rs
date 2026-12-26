//! What's particular to a program on macOS.

use std::env;
use std::ffi::CStr;
use std::path::{Path, PathBuf};

use crate::util::process;

/// As in `packaging/macos/Info.plist`.
pub const BUNDLE_ID: &str = "app.sabiko.desktop";

/// How many files and connections may be open at once. Apps get 256, which
/// torrents and large libraries don't go with.
const OPEN_FILES: libc::rlim_t = 10_240;

/// Gives Sabiko, and all it starts, what a program started in a terminal has:
/// the Dock's `PATH` has none of the folders programs are installed to. To be
/// called before there are any threads.
pub fn prepare() {
    let path = env::var_os("PATH").unwrap_or_default();
    let mut folders: Vec<PathBuf> = env::split_paths(&path).collect();
    for folder in process::usual_folders() {
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    if let Ok(path) = env::join_paths(folders) {
        // SAFETY: there are no other threads that could read it meanwhile.
        unsafe { env::set_var("PATH", path) };
    }
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: only fills in `limit`, and reads it.
    unsafe {
        if libc::getrlimit(libc::RLIMIT_NOFILE, &raw mut limit) == 0 && limit.rlim_cur < OPEN_FILES
        {
            limit.rlim_cur = OPEN_FILES.min(limit.rlim_max);
            libc::setrlimit(libc::RLIMIT_NOFILE, &raw const limit);
        }
    }
}

/// The `.app` a program is the main one of.
pub fn app_of(program: &Path) -> Option<&Path> {
    let contents = program.parent()?.parent()?;
    let app = contents.parent()?;
    let is_app = contents.ends_with("Contents") && app.extension().is_some_and(|e| e == "app");
    is_app.then_some(app)
}

/// Whether Sabiko's app is somewhere it can stay, or what to do.
pub fn check_place(program: &Path) -> Result<(), String> {
    let move_it = "Move Sabiko to your Applications folder first, and open it from there.";
    // One that was downloaded and not moved yet runs from a folder of macOS'
    // own, another one each time.
    let is_elsewhere = program
        .components()
        .any(|c| c.as_os_str() == "AppTranslocation");
    if is_elsewhere || program.starts_with("/Volumes") && is_read_only(program) {
        return Err(move_it.to_owned());
    }
    Ok(())
}

/// A disk image can't be written to.
fn is_read_only(file: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(file) = std::ffi::CString::new(file.as_os_str().as_bytes()) else {
        return false;
    };
    let file: &CStr = &file;
    let mut stats = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: the path ends in a zero, and `stats` is only read when the call
    // says that it was filled in.
    unsafe {
        libc::statfs(file.as_ptr(), stats.as_mut_ptr()) == 0
            && stats.assume_init().f_flags & libc::MNT_RDONLY as u32 != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_its_app() {
        let program = Path::new("/Applications/Sabiko.app/Contents/MacOS/sabiko");
        assert_eq!(app_of(program), Some(Path::new("/Applications/Sabiko.app")));
        assert_eq!(app_of(Path::new("/usr/local/bin/sabiko")), None);
        assert_eq!(app_of(Path::new("/a/target/debug/sabiko")), None);
    }

    #[test]
    fn has_to_be_moved_first() {
        assert!(check_place(Path::new("/Applications/Sabiko.app/Contents/MacOS/sabiko")).is_ok());
        let moved = "/private/var/folders/x/AppTranslocation/1/d/Sabiko.app/Contents/MacOS/sabiko";
        assert!(check_place(Path::new(moved)).is_err());
    }
}
