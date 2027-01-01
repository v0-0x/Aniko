//! Puts a new version's files in the place of this one's. Windows lets a
//! program that runs be renamed, not replaced: the old files are moved aside,
//! and deleted once the new Aniko runs.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use windows_sys::Win32::System::Registry::HKEY_CURRENT_USER;

use super::unpack::unpack;
use super::{Channel, download_release, step};
use crate::backend::Backend;
use crate::desktop::autostart;
use crate::updates::{COMMIT, Stage, Version};
use crate::util::windows::{registry_text, set_registry_text};
use crate::util::{Error, Result};

pub const CHANNEL: Channel = Channel {
    tags: "windows-v",
    is_file: |name| name.ends_with("-portable.zip"),
};

const PROGRAM: &str = "Aniko.exe";
/// Where the new files are until they're all there, and then the old ones.
const NEW: &str = "update.new";
const OLD: &str = "update.old";
/// What only the Electron Aniko has, and the files next to it.
const ELECTRON: &str = r"resources\app.asar";
const ELECTRON_FILES: [&str; 14] = [
    "chrome_100_percent.pak",
    "chrome_200_percent.pak",
    "d3dcompiler_47.dll",
    "dxcompiler.dll",
    "dxil.dll",
    "ffmpeg.dll",
    "icudtl.dat",
    "LICENSE.electron.txt",
    "LICENSES.chromium.html",
    "resources.pak",
    "snapshot_blob.bin",
    "v8_context_snapshot.bin",
    "vk_swiftshader.dll",
    "vk_swiftshader_icd.json",
];
/// What the installer tells Windows of itself.
const INSTALLED: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Aniko";

pub fn is_possible() -> Result<&'static str, String> {
    if COMMIT.is_empty() {
        return Err(
            "This copy isn't a release. Update it with git pull and build it again.".into(),
        );
    }
    folder().map_err(|e| e.to_string())?;
    Ok(
        "Aniko downloads the new version and puts it in this one's place. It's there once Aniko starts again.",
    )
}

/// Aniko's own folder.
fn folder() -> Result<PathBuf> {
    let program = std::env::current_exe()?;
    match (program.file_name(), program.parent()) {
        (Some(name), Some(folder)) if name.eq_ignore_ascii_case(PROGRAM) => Ok(folder.to_owned()),
        _ => Err(Error(format!(
            "This copy's program has another name than {PROGRAM}, so it can't be updated."
        ))),
    }
}

/// Removes what the last update left, once the version before has ended.
pub fn clean_up() {
    let Ok(folder) = folder() else { return };
    if let Err(e) = replace_electron(&folder) {
        crate::log!("updates: what the last Aniko left: {e}");
    }
    for left in [NEW, OLD] {
        if let Err(e) = remove(&folder.join(left)) {
            crate::log!("updates: {left}: {e}");
        }
    }
}

/// The Electron Aniko of before 3.0.70 puts an update's files among its own,
/// where it wasn't installed but unpacked.
fn replace_electron(folder: &Path) -> io::Result<()> {
    autostart::take_over()?;
    if !folder.join(ELECTRON).is_file() {
        return Ok(());
    }
    for name in ELECTRON_FILES {
        match fs::remove_file(folder.join(name)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    remove(&folder.join("locales"))?;
    remove(&folder.join("resources"))
}

fn remove(folder: &Path) -> io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

pub fn install(backend: &Backend, version: &Version) -> Result<()> {
    let folder = folder()?;
    let (new, old) = (folder.join(NEW), folder.join(OLD));
    let couldnt = |e| Error(format!("Aniko can't write to {}: {e}", folder.display()));
    for dir in [&new, &old] {
        remove(dir)
            .and_then(|()| fs::create_dir(dir))
            .map_err(couldnt)?;
    }
    let archive = download_release(backend, version, &old)?;
    step(backend, Stage::Installing, None, "Unpacking…");
    let names = unpack(File::open(&archive)?, &new)?;
    fs::remove_file(archive)?;
    if !names.iter().any(|name| name == PROGRAM) {
        return Err(Error(format!("The new version has no {PROGRAM}.")));
    }
    swap(&folder, &new, &old, &names)?;
    if let Err(e) = tell_windows(&folder, version) {
        crate::log!("updates: {e}");
    }
    let message = "Restart Aniko to use it.";
    step(backend, Stage::Ready, Some(1.0), message);
    Ok(())
}

/// Moves the old files aside and the new ones to where they were, all or none.
fn swap(folder: &Path, new: &Path, old: &Path, names: &[String]) -> Result<()> {
    let mut done = Vec::new();
    for name in names {
        let place = folder.join(name);
        let moves = [
            (place.clone(), old.join(name)),
            (new.join(name), place.clone()),
        ];
        for (from, to) in moves {
            if from == place && !place.exists() {
                continue;
            }
            if let Err(e) = fs::rename(&from, &to) {
                for (from, to) in done.iter().rev() {
                    let _ = fs::rename(to, from);
                }
                let name = from.display();
                return Err(Error(format!("{name} couldn't be put in its place: {e}")));
            }
            done.push((from, to));
        }
    }
    Ok(())
}

/// Has Windows' list of programs show the new version, if this one is in it.
fn tell_windows(folder: &Path, version: &Version) -> io::Result<()> {
    let is_this = registry_text(HKEY_CURRENT_USER, INSTALLED, "InstallLocation")
        .is_some_and(|installed| Path::new(&installed) == folder);
    if is_this {
        set_registry_text(INSTALLED, "DisplayVersion", version.name())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updates::install::unpack::testing::archive;

    #[test]
    fn replaces_all_files_or_none() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let (new, old) = (folder.join(NEW), folder.join(OLD));
        for dir in [&new, &old] {
            fs::create_dir(dir).unwrap();
        }
        fs::write(folder.join(PROGRAM), "old").unwrap();
        let names = unpack(archive(&[PROGRAM, "licenses/a.txt"]), &new).unwrap();
        assert_eq!(names, [PROGRAM, "licenses"]);
        let read = |name: &str| fs::read_to_string(folder.join(name)).unwrap();

        let missing = [PROGRAM.to_owned(), "gone".to_owned()];
        assert!(swap(folder, &new, &old, &missing).is_err());
        assert_eq!(read(PROGRAM), "old");

        swap(folder, &new, &old, &names).unwrap();
        assert_eq!(read(PROGRAM), "new");
        assert_eq!(read("licenses/a.txt"), "new");
        assert_eq!(fs::read_to_string(old.join(PROGRAM)).unwrap(), "old");
    }
}
