//! How the script is found and run on Windows, which has no shell for it: the
//! one that comes with Git runs it, with the curl, sed and grep it needs.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::paths;
use crate::util::process::{command, find_file};
use crate::util::{Error, Result};

/// The script has no extension, and Scoop keeps it in a folder of its own.
pub fn find(name: &str) -> Option<PathBuf> {
    let scoop = || paths::home().join(r"scoop\apps\ani-cli\current").join(name);
    find_file(name).or_else(|| Some(scoop()).filter(|p| p.is_file()))
}

/// What runs the script.
pub fn run(script: &Path) -> Result<Command> {
    let missing =
        || Error::new("ani-cli needs the shell of Git for Windows, which isn't installed.");
    let mut command = command(find_shell().ok_or_else(missing)?);
    // A backslash would mean something else to it.
    command.arg(script.to_string_lossy().replace('\\', "/"));
    Ok(command)
}

pub fn find_shell() -> Option<PathBuf> {
    let programs = ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"];
    let programs = programs.into_iter().filter_map(env::var_os);
    let of_user = env::var_os("LOCALAPPDATA").map(|dir| Path::new(&dir).join("Programs"));
    let gits = programs
        .map(PathBuf::from)
        .chain(of_user)
        .map(|dir| dir.join("Git"))
        .chain([
            paths::programs_dir().join("git"),
            paths::home().join(r"scoop\apps\git\current"),
        ]);
    gits.map(|git| git.join(r"bin\bash.exe"))
        .find(|shell| shell.is_file())
}
