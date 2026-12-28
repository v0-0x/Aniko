//! What each system knows about its files and drives.

#[cfg_attr(unix, path = "unix.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod system;

use std::fs;
use std::path::{Path, PathBuf};

pub use system::{hide, space};

/// Whether two paths lead to one file on the disk.
pub fn is_same(a: &Path, b: &Path) -> bool {
    if let (Ok(a), Ok(b)) = (system::identity(a), system::identity(b)) {
        return a == b;
    }
    // Some drives have nothing else to tell them apart.
    let (a, b) = (fs::canonicalize(a), fs::canonicalize(b));
    a.is_ok_and(|a| b.is_ok_and(|b| a == b))
}

/// Whether a folder is where a drive's files begin.
pub fn is_drive(folder: &Path) -> bool {
    let Ok(folder) = fs::canonicalize(folder) else {
        return false;
    };
    folder
        .parent()
        .is_none_or(|parent| system::is_mounted(&folder, parent))
}

/// Where the drive a file or folder is on begins.
pub fn drive_of(path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .find(|folder| is_drive(folder))
        .map(Path::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_files_and_drives() {
        let dir = tempfile::tempdir().unwrap();
        let [one, link, other] = ["one", "link", "other"].map(|name| dir.path().join(name));
        for file in [&one, &other] {
            fs::write(file, "a").unwrap();
        }
        fs::hard_link(&one, &link).unwrap();
        assert!(is_same(&one, &link));
        assert!(!is_same(&one, &other));
        assert!(!is_same(&one, &dir.path().join("gone")));

        let (size, free) = space(dir.path()).unwrap();
        assert!(size > 0 && free <= size);
        assert!(space(&dir.path().join("gone")).is_none());
    }
    #[test]
    fn knows_where_a_drive_begins() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!is_drive(dir.path()));
        assert!(!is_drive(&dir.path().join("gone")));
        let drive = drive_of(&dir.path().join("gone")).unwrap();
        assert!(is_drive(&drive) && dir.path().starts_with(drive));
    }
}
