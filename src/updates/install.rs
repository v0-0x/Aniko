//! Builds a new version as an Arch package, and installs it.

use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::LazyLock;
use std::thread;
use std::time::{Duration, Instant};

use regex::Regex;

use super::github::GitHub;
use super::{Stage, Version, change, log};
use crate::backend::Backend;
use crate::paths;
use crate::util::format::file_size;
use crate::util::process::{Running, find_program};
use crate::util::{Error, Result};

/// Where the package installs Sabiko: only that copy updates itself.
const PACKAGED: &str = "/usr/bin/sabiko";
/// What building Sabiko needs.
const TOOLS: &str = "sudo pacman -S --needed base-devel cargo clang cmake nasm";
const MAX_BUILD: Duration = Duration::from_secs(90 * 60);

pub fn is_possible() -> Result<&'static str, String> {
    let is_packaged = std::env::current_exe().is_ok_and(|program| {
        // Once it's replaced, its name says so.
        let program = program.to_string_lossy();
        program.strip_suffix(" (deleted)").unwrap_or(&program) == PACKAGED
    });
    if !is_packaged {
        return Err("This copy isn't the Arch package. Update it with git pull and build it again, or install the package.".into());
    }
    for tool in ["makepkg", "pacman"] {
        if find_program(tool).is_none() {
            return Err(format!("Updating needs {tool}: {TOOLS}"));
        }
    }
    Ok(
        "Sabiko downloads the new version, builds it and installs it with pacman, which asks for your password. Building takes some minutes.",
    )
}

pub fn install(backend: &Backend, version: &Version) -> Result<()> {
    let dir = paths::cache_dir().join("update");
    let failed = |what: &str| {
        let what = what.to_owned();
        move |e: io::Error| Error(format!("{what}: {e}"))
    };
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(failed("The last update's files couldn't be removed"))?;
    }
    let source = dir.join("src");
    let packages = dir.join("pkg");
    for dir in [&source, &packages] {
        fs::create_dir_all(dir).map_err(failed("There's no room to build it"))?;
    }
    let archive = dir.join("source.tar.gz");
    download(backend, version, &archive)?;
    unpack(&archive, &source)?;
    let built = build(backend, version, &source, &packages);
    // Large, and of no more use.
    let _ = fs::remove_dir_all(&source);
    let _ = fs::remove_file(&archive);
    match built? {
        Some(package) => install_package(backend, version, &package),
        None => Ok(()),
    }
}

fn step(backend: &Backend, stage: Stage, progress: Option<f32>, message: impl Into<String>) {
    let message = message.into();
    change(backend, |status| {
        status.stage = stage;
        status.progress = progress;
        status.message = message;
    });
}

fn download(backend: &Backend, version: &Version, archive: &Path) -> Result<()> {
    let couldnt = |e: String| Error(format!("The new version couldn't be downloaded. {e}"));
    let mut response = GitHub::new()
        .source(&version.commit)
        .map_err(|e| couldnt(e.explain().0))?;
    let size = response.body().content_length();
    let mut body = response.body_mut().as_reader();
    let mut file = File::create(archive)?;
    let mut buffer = vec![0; 256 << 10];
    let mut done = 0;
    loop {
        let read = body.read(&mut buffer).map_err(|e| couldnt(e.to_string()))?;
        if read == 0 {
            return Ok(());
        }
        file.write_all(&buffer[..read])?;
        done += read as u64;
        let progress = size.map(|size| done as f32 / size.max(1) as f32);
        let message = format!("Downloading… {}", file_size(done.cast_signed()));
        step(backend, Stage::Downloading, progress, message);
    }
}

fn unpack(archive: &Path, dir: &Path) -> Result<()> {
    // Its names all start with a folder of their own. `tar` keeps them in
    // `dir` whatever they are.
    let output = Command::new("tar")
        .args(["--strip-components=1", "-xzf"])
        .arg(archive)
        .arg("-C")
        .arg(dir)
        .stdin(Stdio::null())
        .output()?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        return Err(Error(format!(
            "The new version couldn't be unpacked. {said}"
        )));
    }
    Ok(())
}

/// The package a line like `-> cmake>=3` in makepkg's list of those that aren't
/// installed is about, unless it's one of [`TOOLS`].
fn missing_package(line: &str) -> Option<String> {
    let name = line.trim_start().strip_prefix("-> ")?;
    let name = name.split(['<', '>', '=']).next()?.trim();
    let is_name = |c: char| c.is_ascii_alphanumeric() || "@._+-".contains(c);
    let is_new = !TOOLS.split(' ').any(|tool| tool == name);
    (is_new && !name.is_empty() && name.chars().all(is_name)).then(|| name.to_owned())
}

/// How far a build is, by what `makepkg` and `cargo` print.
fn build_step(line: &str, crates: usize, total: usize) -> Option<(f32, String)> {
    if line.starts_with("==> Checking") {
        Some((0.02, "Checking what the build needs…".into()))
    } else if line.starts_with("Compiling ") || line.starts_with("Downloaded ") {
        // The last one, Sabiko itself, takes about as long as all others.
        let done = (crates as f32 / total.max(1) as f32).min(1.0);
        Some((
            0.05 + 0.45 * done,
            format!("Building… {} of {total}", crates.min(total)),
        ))
    } else if line.starts_with("==> Starting package()") {
        Some((0.95, "Making the package…".into()))
    } else {
        None
    }
}

/// The package that was made. `None` when tools are missing, which is said.
fn build(
    backend: &Backend,
    version: &Version,
    source: &Path,
    packages: &Path,
) -> Result<Option<PathBuf>> {
    let recipe = source.join("packaging/arch");
    if !recipe.join("PKGBUILD").is_file() {
        return Err(Error::new("The new version has no PKGBUILD."));
    }
    step(backend, Stage::Building, Some(0.0), "Building…");
    let lock = fs::read_to_string(source.join("Cargo.lock")).unwrap_or_default();
    let total = lock.matches("[[package]]").count();
    let mut command = with_output("makepkg");
    command
        .args(["-f", "--noconfirm", "--nocheck"])
        .current_dir(recipe)
        // The downloaded source doesn't say which commit it is.
        .env("SABIKO_COMMIT", &version.commit)
        .env("SABIKO_VERSION", &version.number)
        .env("PKGDEST", packages)
        // Its messages are read below.
        .env("LC_ALL", "C");
    let mut crates = 0;
    let mut is_missing = false;
    let mut missing = Vec::new();
    let mut problem = String::new();
    let status = run(backend, &mut command, MAX_BUILD, |line| {
        if line.starts_with("Compiling ") {
            crates += 1;
        }
        if let Some((progress, message)) = build_step(line, crates, total) {
            step(backend, Stage::Building, Some(progress), message);
        }
        is_missing |= line.contains("Missing dependencies")
            || line.contains("Could not resolve all dependencies")
            || line.starts_with("==> ERROR: Cannot find the");
        if is_missing {
            missing.extend(missing_package(line));
        }
        if let Some(said) = line.strip_prefix("==> ERROR: ") {
            problem = said.to_owned();
        }
    })?;
    let Some(status) = status else {
        return Err(Error::new("The build took too long and was stopped."));
    };
    if is_missing {
        change(backend, |status| {
            status.stage = Stage::Failed;
            status.message =
                "Building Sabiko needs programs that aren't installed. Install them, then try again."
                    .into();
            status.command = [TOOLS, &missing.join(" ")].join(" ").trim_end().to_owned();
        });
        return Ok(None);
    }
    if !status.success() {
        return Err(Error(format!("The build failed. {problem}")));
    }
    find_package(packages).map(Some)
}

fn find_package(dir: &Path) -> Result<PathBuf> {
    let is_package = |path: &PathBuf| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        name.starts_with("sabiko")
            && name.contains(".pkg.tar")
            && !name.contains("-debug-")
            && !name.ends_with(".sig")
    };
    fs::read_dir(dir)?
        .flatten()
        .map(|entry| entry.path())
        .find(is_package)
        .ok_or(Error::new("The build made no package."))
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
    let Some(status) = run(backend, &mut command, MAX_BUILD, |_| {})? else {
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

/// Runs a program, with each line it prints. `None` when it took too long.
fn run(
    backend: &Backend,
    command: &mut Command,
    limit: Duration,
    mut on_line: impl FnMut(&str) + Send,
) -> Result<Option<ExitStatus>> {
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
                        on_line(line);
                    }
                }
            }
        });
        Ok(running.wait(|| started.elapsed() > limit)?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_to_install() {
        assert_eq!(missing_package("  -> meson>=1.2").as_deref(), Some("meson"));
        for line in ["  -> cmake", "==> Missing dependencies:", "  -> a b; rm"] {
            assert_eq!(missing_package(line), None, "{line}");
        }
    }

    #[test]
    fn follows_the_build() {
        let step = |line, crates| build_step(line, crates, 100).map(|(progress, _)| progress);
        assert_eq!(
            step("==> Checking buildtime dependencies...", 0),
            Some(0.02)
        );
        assert_eq!(step("Compiling libc v0.2", 50), Some(0.275));
        assert_eq!(step("Compiling sabiko v0.1.0", 200), Some(0.5));
        assert_eq!(step("Finished", 100), None);
    }

    #[test]
    fn finds_the_package() {
        let dir = tempfile::tempdir().unwrap();
        assert!(find_package(dir.path()).is_err());
        for name in [
            "sabiko-git-debug-0.1.2-1-x86_64.pkg.tar.zst",
            "sabiko-git-0.1.2-1-x86_64.pkg.tar.zst",
        ] {
            fs::write(dir.path().join(name), "").unwrap();
        }
        let found = find_package(dir.path()).unwrap();
        assert!(found.ends_with("sabiko-git-0.1.2-1-x86_64.pkg.tar.zst"));
    }
}
