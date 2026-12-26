//! Downloads the new version's Arch package, and has pacman install it.

use std::fs;
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::LazyLock;
use std::thread;
use std::time::{Duration, Instant};

use regex::Regex;

use super::{Channel, download_release, step};
use crate::backend::Backend;
use crate::paths;
use crate::updates::{Stage, Version, change};
use crate::util::process::{Running, find_program};
use crate::util::{Error, Result};

/// The last lines printed, which are shown.
const MAX_LOG: usize = 20;

pub const CHANNEL: Channel = Channel {
    tags: "arch-v",
    is_file: |name| name.ends_with("-x86_64.pkg.tar.zst"),
};

/// Where the package installs Sabiko: only that copy updates itself.
const PACKAGED: &str = "/usr/bin/sabiko";
const FILE: &str = "sabiko.pkg.tar.zst";
/// Also for entering the password.
const PATIENCE: Duration = Duration::from_secs(30 * 60);

pub fn is_possible() -> Result<&'static str, String> {
    let is_packaged = std::env::current_exe().is_ok_and(|program| {
        // Once it's replaced, its name says so.
        let program = program.to_string_lossy();
        program.strip_suffix(" (deleted)").unwrap_or(&program) == PACKAGED
    });
    if !is_packaged || find_program("pacman").is_none() {
        return Err("This copy isn't the Arch package. Update it with git pull and build it again, or install the package.".into());
    }
    if !cfg!(target_arch = "x86_64") {
        return Err("There's no finished package for this kind of processor. Update it with git pull and makepkg.".into());
    }
    Ok(
        "Sabiko downloads the new version and installs it with pacman, which asks for your password.",
    )
}

fn dir() -> PathBuf {
    paths::cache_dir().join("update")
}

/// Removes what the last update left.
pub fn clean_up() {
    if let Err(e) = remove() {
        crate::log!("updates: {e}");
    }
}

fn remove() -> io::Result<()> {
    match fs::remove_dir_all(dir()) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

pub fn install(backend: &Backend, version: &Version) -> Result<()> {
    remove()
        .and_then(|()| fs::create_dir_all(dir()))
        .map_err(|e| Error(format!("Sabiko can't write to {}: {e}", dir().display())))?;
    let file = download_release(backend, version, &dir())?;
    let package = dir().join(FILE);
    fs::rename(file, &package)?;
    install_package(backend, version, &package)
}

fn install_package(backend: &Backend, version: &Version, package: &Path) -> Result<()> {
    let quoted = package.to_string_lossy().replace('\'', r"'\''");
    let by_hand = format!("sudo pacman -U '{quoted}'");
    let needs_terminal = |why: &str| {
        change(backend, |status| {
            status.stage = Stage::Ready;
            status.message = format!("{why} Run this in a terminal, then restart Sabiko.");
            status.command.clone_from(&by_hand);
        });
    };
    if find_program("pkexec").is_none() {
        needs_terminal("Sabiko can't ask for your password: pkexec isn't installed.");
        return Ok(());
    }
    let message = format!("Installing {}: enter your password…", version.name());
    step(backend, Stage::Installing, None, message);
    let mut command = with_output("pkexec");
    command.args(["pacman", "-U", "--noconfirm"]).arg(package);
    let Some(status) = run(backend, &mut command, PATIENCE)? else {
        return Err(Error::new("Nobody entered the password."));
    };
    match status.code() {
        Some(0) => step(
            backend,
            Stage::Ready,
            Some(1.0),
            "Restart Sabiko to use it.",
        ),
        Some(126) => return Err(Error::new("Cancelled.")),
        // Nothing there that could ask.
        Some(127) => needs_terminal("Sabiko couldn't get permission to install it."),
        _ => {
            change(backend, |status| status.command = by_hand);
            return Err(Error::new("pacman couldn't install it."));
        }
    }
    Ok(())
}

/// A program whose errors come with the rest of what it prints.
fn with_output(program: &str) -> Command {
    let mut command = Command::new("sh");
    command
        .args(["-c", r#"exec "$@" 2>&1"#, "sh", program])
        .stdin(Stdio::null())
        .stdout(Stdio::piped());
    command
}

/// Runs a program, and shows what it prints. `None` when it took too long.
fn run(backend: &Backend, command: &mut Command, limit: Duration) -> Result<Option<ExitStatus>> {
    static STYLES: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\x1b(\[[0-9;?]*[A-Za-z]|[()][A-Z0-9]|[>=])").unwrap());
    let started = Instant::now();
    let mut running = Running::start(command)?;
    let output = running.child().stdout.take();
    thread::scope(|scope| {
        scope.spawn(|| {
            let Some(output) = output else { return };
            // Progress is printed over itself, with `\r`.
            let lines = BufReader::new(output).split(b'\n').map_while(Result::ok);
            for lines in lines {
                let lines = String::from_utf8_lossy(&lines);
                for line in lines.split('\r') {
                    let line = STYLES.replace_all(line, "");
                    let line = line.trim();
                    if !line.is_empty() {
                        log(backend, line);
                    }
                }
            }
        });
        Ok(running.wait(|| started.elapsed() > limit)?)
    })
}

/// Keeps what was printed last.
fn log(backend: &Backend, line: &str) {
    change(backend, |status| {
        if status.log.len() == MAX_LOG {
            status.log.remove(0);
        }
        status.log.push(line.chars().take(300).collect());
    });
}
