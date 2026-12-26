//! A new version as a file of its release.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use zip::ZipArchive;

use super::download;
use crate::backend::Backend;
use crate::updates::Version;
use crate::updates::github::GitHub;
use crate::util::{Error, Result, checksum};

/// Far more than Sabiko has.
const LARGEST: u64 = 2 << 30;

/// Downloads a new version's file into a folder, and makes sure that it's the
/// one GitHub has.
pub fn download_release(backend: &Backend, version: &Version, dir: &Path) -> Result<PathBuf> {
    let missing = || Error::new("The new version has no file for this system.");
    let asset = version.file.as_ref().ok_or_else(missing)?;
    let to = dir.join("download");
    download(backend, &to, || GitHub::new().file(asset))?;
    checksum::check(&to, asset.size, asset.digest.as_deref())?;
    Ok(to)
}

/// Unpacks a version, and returns the names of what's at its top. Links aren't
/// made: no version has any.
pub fn unpack(archive: impl io::Read + io::Seek, to: &Path) -> Result<Vec<String>> {
    let couldnt = |e: String| Error(format!("The new version couldn't be unpacked. {e}"));
    let mut archive = ZipArchive::new(archive).map_err(|e| couldnt(e.to_string()))?;
    let mut names: Vec<String> = Vec::new();
    let mut room = LARGEST;
    for index in 0..archive.len() {
        let entry = archive.by_index(index);
        let mut entry = entry.map_err(|e| couldnt(e.to_string()))?;
        let inside = entry.enclosed_name();
        let path = inside.ok_or_else(|| couldnt("One of its names isn't allowed.".into()))?;
        let first = path.components().next();
        let first = first.map(|c| c.as_os_str().to_string_lossy().into_owned());
        names.extend(first.filter(|first| !names.contains(first)));
        let path = to.join(path);
        if entry.is_symlink() {
            return Err(couldnt("It has links.".into()));
        }
        if entry.is_dir() {
            fs::create_dir_all(path)?;
            continue;
        }
        room = (room.checked_sub(entry.size())).ok_or_else(|| couldnt("It's too large.".into()))?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let (size, mode) = (entry.size(), entry.unix_mode());
        let mut file = File::create(path)?;
        io::copy(&mut io::Read::take(&mut entry, size), &mut file)?;
        make_runnable(&file, mode)?;
    }
    Ok(names)
}

/// Programs stay programs.
#[cfg(unix)]
fn make_runnable(file: &File, mode: Option<u32>) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    if mode.is_some_and(|mode| mode & 0o100 != 0) {
        file.set_permissions(fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn make_runnable(_: &File, _: Option<u32>) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
pub mod testing {
    use std::io::{Cursor, Write};

    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    /// A version with these files.
    pub fn archive(files: &[&str]) -> Cursor<Vec<u8>> {
        let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
        for name in files {
            let options = SimpleFileOptions::default().unix_permissions(0o755);
            archive.start_file(*name, options).unwrap();
            archive.write_all(b"new").unwrap();
        }
        archive.finish().unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::testing::archive;
    use super::*;

    #[test]
    fn stays_in_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["../evil", r"..\evil", "/evil", r"C:\evil"] {
            let inside = dir.path().join("in");
            let _ = unpack(archive(&[name]), &inside);
            assert!(!dir.path().join("evil").exists(), "{name}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn programs_can_run() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let names = unpack(archive(&["Sabiko.app/Contents/MacOS/sabiko"]), dir.path()).unwrap();
        assert_eq!(names, ["Sabiko.app"]);
        let program = dir.path().join("Sabiko.app/Contents/MacOS/sabiko");
        let mode = fs::metadata(program).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
    }
}
