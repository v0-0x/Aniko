//! Puts a new version's app in the place of this one's. The one that runs can
//! be moved aside meanwhile, and is deleted once the new Sabiko runs.

use std::env;
use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::release::{download_release, unpack};
use super::{Channel, step};
use crate::backend::Backend;
use crate::updates::{COMMIT, Stage, Version};
use crate::util::process::command;
use crate::util::{Error, Result, macos};

pub const CHANNEL: Channel = Channel {
    tags: "macos-v",
    builds_betas: false,
    is_file: |name| name.ends_with("-macos-universal.zip"),
};

const APP: &str = "Sabiko.app";
/// Next to the app, as moving it there from another drive wouldn't be one
/// step.
const FOLDER: &str = ".sabiko-update";
/// The version before, in there.
const OLD: &str = "old.app";

pub fn is_possible() -> Result<&'static str, String> {
    let by_hand = "This copy isn't a release. Update it with git pull and build it again.";
    if COMMIT.is_empty() {
        return Err(by_hand.into());
    }
    let program = env::current_exe().map_err(|e| e.to_string())?;
    macos::app_of(&program).ok_or(by_hand)?;
    macos::check_place(&program)?;
    Ok(
        "Sabiko downloads the new version and puts it in this one's place. It's there once Sabiko starts again.",
    )
}

/// The app, and the folder next to it an update uses.
fn places() -> Result<(PathBuf, PathBuf)> {
    let program = env::current_exe()?;
    let app = macos::app_of(&program).ok_or(Error::new("This copy isn't an app."))?;
    Ok((app.to_owned(), app.with_file_name(FOLDER)))
}

/// Removes what the last update left, once the version before has ended.
pub fn clean_up() {
    let Ok((_, folder)) = places() else { return };
    if let Err(e) = remove(&folder) {
        crate::log!("updates: {e}");
    }
}

fn remove(folder: &Path) -> std::io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

pub fn install(backend: &Backend, version: &Version) -> Result<()> {
    let (app, folder) = places()?;
    remove(&folder)
        .and_then(|()| fs::create_dir(&folder))
        .map_err(|e| {
            let place = folder.parent().unwrap_or(&folder);
            Error(format!("Sabiko can't write to {}: {e}", place.display()))
        })?;
    let result = replace(backend, version, &app, &folder);
    if result.is_err() {
        let _ = remove(&folder);
    }
    result
}

fn replace(backend: &Backend, version: &Version, app: &Path, folder: &Path) -> Result<()> {
    let archive = download_release(backend, version, folder)?;
    step(backend, Stage::Installing, None, "Unpacking…");
    unpack(File::open(&archive)?, folder)?;
    fs::remove_file(archive)?;
    let new = folder.join(APP);
    check(&new)?;
    swap(app, &new, &folder.join(OLD))?;
    let message = "Restart Sabiko to use it.";
    step(backend, Stage::Ready, Some(1.0), message);
    Ok(())
}

/// Macs with Apple silicon don't start an app whose files aren't those that
/// were signed.
fn check(app: &Path) -> Result<()> {
    if !app.join("Contents/MacOS/sabiko").is_file() {
        return Err(Error(format!("The new version has no {APP}.")));
    }
    let said = command("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(app)
        .output()?;
    if said.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&said.stderr);
    Err(Error(format!("The new version is damaged. {}", why.trim())))
}

/// Moves the old app aside and the new one to where it was, or neither.
fn swap(app: &Path, new: &Path, old: &Path) -> Result<()> {
    let couldnt = |e: std::io::Error| {
        Error(if e.kind() == ErrorKind::PermissionDenied {
            "macOS doesn't let Sabiko change apps. Allow it in System Settings › Privacy & Security › App Management, and try again.".into()
        } else {
            format!("The new version couldn't be put in its place: {e}")
        })
    };
    fs::rename(app, old).map_err(couldnt)?;
    fs::rename(new, app).map_err(|e| {
        let _ = fs::rename(old, app);
        couldnt(e)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_the_app_or_leaves_it() {
        let dir = tempfile::tempdir().unwrap();
        let [app, new, old] = [APP, "new.app", OLD].map(|name| dir.path().join(name));
        for (app, text) in [(&app, "old"), (&new, "new")] {
            fs::create_dir(app).unwrap();
            fs::write(app.join("a"), text).unwrap();
        }
        let read = || fs::read_to_string(app.join("a")).unwrap();
        assert!(swap(&app, &dir.path().join("gone.app"), &old).is_err());
        assert_eq!(read(), "old");
        swap(&app, &new, &old).unwrap();
        assert_eq!(read(), "new");
        assert!(old.is_dir() && !new.exists());
    }
}
