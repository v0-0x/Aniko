//! Running other programs.

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// How long a program gets to clean up once it's asked to stop.
const GRACE: Duration = Duration::from_secs(5);

/// A program given by its path, or by a name in `PATH` or where scripts
/// usually are (a desktop session's `PATH` is often shorter than a shell's).
pub fn find_program(name: &str) -> Option<PathBuf> {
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
    let usual = ["/usr/local/bin", "/opt/homebrew/bin"].map(PathBuf::from);
    env::split_paths(&path)
        .chain([crate::paths::home().join(".local/bin")])
        .chain(usual)
        .map(|dir| dir.join(format!("{name}{}", env::consts::EXE_SUFFIX)))
        .find(|p| p.is_file())
}

/// `PATH` with a folder before all others.
pub fn path_with(first: &Path) -> OsString {
    let path = env::var_os("PATH").unwrap_or_default();
    let dirs = std::iter::once(first.to_owned()).chain(env::split_paths(&path));
    env::join_paths(dirs).unwrap_or(path)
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
    unsafe { std::os::unix::process::CommandExt::pre_exec(command, ask) };
}

/// A program that's running, with all it started itself.
pub struct Running(Child);

impl Running {
    pub fn start(command: &mut Command) -> std::io::Result<Self> {
        // A group of its own, so that stopping it stops what it started too.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(command, 0);
        #[cfg(target_os = "linux")]
        end_with_parent(command);
        command.spawn().map(Self)
    }

    pub fn child(&mut self) -> &mut Child {
        &mut self.0
    }

    /// Waits for it to end, or stops it once `should_stop` says so. `None`
    /// when it was stopped.
    pub fn wait(
        &mut self,
        mut should_stop: impl FnMut() -> bool,
    ) -> std::io::Result<Option<ExitStatus>> {
        loop {
            if let Some(status) = self.0.try_wait()? {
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
    #[cfg(unix)]
    pub fn pause(&self, is_paused: bool) {
        self.signal(if is_paused {
            libc::SIGSTOP
        } else {
            libc::SIGCONT
        });
    }

    /// Asks it to stop, and makes it after a while.
    pub fn stop(&mut self) {
        #[cfg(unix)]
        {
            self.signal(libc::SIGTERM);
            // One that's paused wouldn't hear it.
            self.signal(libc::SIGCONT);
            let asked = Instant::now();
            while asked.elapsed() < GRACE {
                if !matches!(self.0.try_wait(), Ok(None)) {
                    return;
                }
                thread::sleep(Duration::from_millis(20));
            }
            self.signal(libc::SIGKILL);
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }

    #[cfg(unix)]
    fn signal(&self, signal: i32) {
        if let Ok(group) = i32::try_from(self.0.id()) {
            // SAFETY: only sends a signal, to the group made in `start`, whose
            // leader hasn't been waited for: its id can't be another's.
            unsafe { libc::kill(-group, signal) };
        }
    }
}

/// Starts a program that goes on by itself, also after Sabiko ends.
pub fn detach(command: &mut Command) -> std::io::Result<()> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    let mut child = command.spawn()?;
    // Someone has to take note of its end.
    thread::spawn(move || child.wait());
    Ok(())
}

/// Shows a folder in the system's file manager.
pub fn open_folder(folder: &Path) -> crate::util::Result<()> {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    detach(Command::new(program).arg(folder))
        .map_err(|e| crate::util::Error(format!("The folder couldn't be opened: {e}")))
}
