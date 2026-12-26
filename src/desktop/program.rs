//! Sabiko's own file: whether a newer one took its place, starting that, and
//! having the desktop see its icon.

use std::env;
use std::ffi::OsStr;
use std::fs::{self, Metadata};
use std::io;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::backend::Backend;
use crate::util::process::find_program;

/// The version whose icons the desktop was told of.
const ICONS: &str = "desktop:icons";

/// What has desktops look for new icons and programs. They'd show the old
/// ones until the next login otherwise.
const REFRESHERS: [(&str, &[&str]); 4] = [
    (
        "dbus-send",
        &[
            "--type=signal",
            "/KIconLoader",
            "org.kde.KIconLoader.iconChanged",
            "int32:0",
        ],
    ),
    ("kbuildsycoca6", &["--noincremental"]),
    ("kbuildsycoca5", &["--noincremental"]),
    ("xdg-desktop-menu", &["forceupdate"]),
];

/// The program that runs, as it was when it started.
pub struct Program {
    path: PathBuf,
    file: Option<Metadata>,
}

impl Program {
    /// Ask at once: an update puts another file in its place.
    pub fn this() -> io::Result<Self> {
        Ok(Self::at(env::current_exe()?))
    }

    fn at(path: PathBuf) -> Self {
        Self {
            file: fs::metadata(&path).ok(),
            path,
        }
    }

    /// Whether another one is installed there now.
    pub fn was_replaced(&self) -> bool {
        let look = |file: &Metadata| (file.len(), file.modified().ok());
        match (&self.file, fs::metadata(&self.path)) {
            (Some(before), Ok(now)) => look(before) != look(&now),
            _ => false,
        }
    }

    /// Becomes the Sabiko that's installed now, a newer one maybe. Only
    /// returns when that didn't work.
    pub fn start_again<A: AsRef<OsStr>>(
        &self,
        arguments: impl IntoIterator<Item = A>,
    ) -> io::Error {
        let mut command = Command::new(&self.path);
        command.args(arguments);
        #[cfg(unix)]
        return std::os::unix::process::CommandExt::exec(&mut command);
        #[cfg(not(unix))]
        match crate::util::process::detach(&mut command) {
            Ok(()) => std::process::exit(0),
            Err(e) => e,
        }
    }

    /// Has the desktop show this version's icon, once for each version.
    pub fn show_icons(&self, backend: &Backend) {
        let version = env!("CARGO_PKG_VERSION");
        let known: Option<String> = backend.db.get_kv(ICONS);
        if known.as_deref() == Some(version) || !self.path.starts_with("/usr") {
            return;
        }
        for (program, arguments) in REFRESHERS {
            let Some(program) = find_program(program) else {
                continue;
            };
            let mut command = Command::new(program);
            command.args(arguments);
            let quiet = command.stdin(Stdio::null()).stdout(Stdio::null());
            if let Err(e) = quiet.stderr(Stdio::null()).status() {
                crate::log!("icons: {e}");
            }
        }
        if let Err(e) = backend.db.set_kv(ICONS, version) {
            crate::log!("icons: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sees_that_it_was_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sabiko");
        fs::write(&path, "old").unwrap();
        let program = Program::at(path.clone());
        assert!(!program.was_replaced());
        fs::remove_file(&path).unwrap();
        // Halfway through an update there's nothing to start.
        assert!(!program.was_replaced());
        fs::write(&path, "newer").unwrap();
        assert!(program.was_replaced());
    }
}
