//! What each system knows about its files and drives.

#[cfg_attr(unix, path = "unix.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod system;

use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub use system::{dates_folders, device, hide, space};

/// Some drives tell times apart by two seconds only: what changed so lately
/// may change again without it showing.
const COARSE: Duration = Duration::from_secs(3);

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

/// When something last came into a folder, went from it or was renamed there,
/// in nanoseconds since 1970: only good for comparing. Not every drive notes it:
/// see [`dates_folders`].
pub fn time_of_change(folder: &Metadata) -> Option<i64> {
    let time = system::time_of_change(folder)?;
    let since = time.duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(since.as_nanos()).ok()
}

/// Whether what changes from now on will have another time than this one.
pub fn is_past(time: i64) -> bool {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.map_or(0, |since| since.as_nanos() as i64);
    now.abs_diff(time) > COARSE.as_nanos() as u64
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
