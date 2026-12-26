//! Running programs where there are signals: Linux and macOS.

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

use crate::paths;

/// Where programs may be that aren't in `PATH`.
pub fn usual_folders() -> Vec<PathBuf> {
    vec![
        #[cfg(target_os = "macos")]
        paths::programs_dir(),
        paths::home().join(".local/bin"),
        "/usr/local/bin".into(),
        "/opt/homebrew/bin".into(),
    ]
}

/// Nothing opens a window by itself here.
pub fn hide(_: &mut Command) {}

/// What's meant for Sabiko, like Ctrl+C in a terminal, isn't for it.
pub fn set_apart(command: &mut Command) {
    command.process_group(0);
}

/// Opens a folder as the desktop does it.
pub fn open(folder: &Path) -> std::io::Result<()> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    super::detach(Command::new(program).arg(folder))
}

/// Has a program stop when Sabiko is killed, and can't stop it any more.
#[cfg(target_os = "linux")]
fn end_with_parent(command: &mut Command) {
    let ask = || {
        // SAFETY: only sets what this process is sent when its parent ends.
        unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) };
        Ok(())
    };
    // SAFETY: `ask` only makes a system call, which is fine after a fork.
    unsafe { command.pre_exec(ask) };
}

/// A program and what it started, by the first one's number.
pub struct Group(i32);

impl Group {
    pub fn start(command: &mut Command) -> std::io::Result<(Child, Self)> {
        command.process_group(0);
        #[cfg(target_os = "linux")]
        end_with_parent(command);
        let child = command.spawn()?;
        let group = Self(child.id().cast_signed());
        Ok((child, group))
    }

    pub fn pause(&self, is_paused: bool) {
        self.signal(if is_paused {
            libc::SIGSTOP
        } else {
            libc::SIGCONT
        });
    }

    /// Says whether it can be asked.
    pub fn ask_to_stop(&self) -> bool {
        self.signal(libc::SIGTERM);
        // One that's paused wouldn't hear it.
        self.signal(libc::SIGCONT);
        true
    }

    pub fn kill(&self) {
        self.signal(libc::SIGKILL);
    }

    fn signal(&self, signal: i32) {
        // SAFETY: only sends a signal, to the group made in `start`, whose
        // leader hasn't been waited for: its number can't be another's.
        unsafe { libc::kill(-self.0, signal) };
    }
}
