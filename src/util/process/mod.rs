//! Running other programs.

#[cfg_attr(unix, path = "unix.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod system;

use std::env;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use system::Group;
#[cfg(target_os = "macos")]
pub use system::usual_folders;

/// How long a program gets to clean up once it's asked to stop.
const GRACE: Duration = Duration::from_secs(5);

/// A program given by its path, or by a name in `PATH` or where programs
/// usually are (a desktop session's `PATH` is often shorter than a shell's).
pub fn find_program(name: &str) -> Option<PathBuf> {
    let name = name.trim();
    let suffix = env::consts::EXE_SUFFIX;
    if name.is_empty() || name.to_lowercase().ends_with(suffix) {
        find_file(name)
    } else {
        find_file(&format!("{name}{suffix}"))
    }
}

/// The same for a file with just that name.
pub fn find_file(name: &str) -> Option<PathBuf> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    if let Some(rest) = name.strip_prefix("~/") {
        return Some(crate::paths::home().join(rest)).filter(|p| p.is_file());
    }
    if name.contains(['/', '\\']) {
        return Some(PathBuf::from(name)).filter(|p| p.is_file());
    }
    let path = env::var_os("PATH").unwrap_or_default();
    let find = |dirs: &mut dyn Iterator<Item = PathBuf>| {
        dirs.map(|dir| dir.join(name)).find(|p| p.is_file())
    };
    find(&mut env::split_paths(&path)).or_else(|| find(&mut system::usual_folders().into_iter()))
}

/// `PATH` with a folder before all others.
pub fn path_with(first: &Path) -> OsString {
    let path = env::var_os("PATH").unwrap_or_default();
    let dirs = std::iter::once(first.to_owned()).chain(env::split_paths(&path));
    env::join_paths(dirs).unwrap_or(path)
}

/// A program to run without it opening a window for what it prints.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    system::hide(&mut command);
    command
}

/// A program that's running, with all it started itself.
pub struct Running {
    child: Child,
    group: Group,
}

impl Running {
    pub fn start(command: &mut Command) -> std::io::Result<Self> {
        // A group of its own, so that stopping it stops what it started too.
        let (child, group) = Group::start(command)?;
        Ok(Self { child, group })
    }

    pub fn child(&mut self) -> &mut Child {
        &mut self.child
    }

    /// Waits for it to end, or stops it once `should_stop` says so. `None`
    /// when it was stopped.
    pub fn wait(
        &mut self,
        mut should_stop: impl FnMut() -> bool,
    ) -> std::io::Result<Option<ExitStatus>> {
        loop {
            if let Some(status) = self.child.try_wait()? {
                return Ok(Some(status));
            }
            if should_stop() {
                self.stop();
                return Ok(None);
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Has it wait, or go on.
    pub fn pause(&self, is_paused: bool) {
        self.group.pause(is_paused);
    }

    /// Asks it to stop, and makes it after a while.
    pub fn stop(&mut self) {
        if self.group.ask_to_stop() {
            let asked = Instant::now();
            while asked.elapsed() < GRACE {
                if !matches!(self.child.try_wait(), Ok(None)) {
                    return;
                }
                thread::sleep(Duration::from_millis(20));
            }
        }
        self.group.kill();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Starts a program that goes on by itself, also after Sabiko ends.
pub fn detach(command: &mut Command) -> std::io::Result<()> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    system::set_apart(command);
    let mut child = command.spawn()?;
    // Someone has to take note of its end.
    thread::spawn(move || child.wait());
    Ok(())
}

/// Shows a folder in the system's file manager.
pub fn open_folder(folder: &Path) -> crate::util::Result<()> {
    system::open(folder)
        .map_err(|e| crate::util::Error(format!("The folder couldn't be opened: {e}")))
}
