//! What installs each program on macOS: ready-made builds for this kind of
//! Mac, which need neither Homebrew nor a password.

use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use super::download::{Release, Work};
use crate::backend::Backend;
use crate::util::process::command;
use crate::util::{Error, Result};

const ANI_CLI: &str = "https://raw.githubusercontent.com/pystardust/ani-cli/master/ani-cli";
const IS_ARM: bool = cfg!(target_arch = "aarch64");

/// mpv, for a window of its own, only comes with Homebrew.
pub fn can_install(program: &str) -> bool {
    matches!(program, "ani-cli" | "ffmpeg" | "yt-dlp" | "GitHub CLI")
}

pub fn install(backend: &Backend, program: &'static str) -> Result<()> {
    let work = &Work::new(backend, program)?;
    match program {
        "ani-cli" => ani_cli(work),
        "ffmpeg" => ["ffmpeg", "ffprobe"]
            .into_iter()
            .try_for_each(|name| ffmpeg(work, name)),
        "yt-dlp" => yt_dlp(work),
        "GitHub CLI" => github_cli(work),
        name => Err(Error(format!("{name} can't be installed from here."))),
    }
}

/// ffmpeg's own page leads to these; those on GitHub are older, for when that
/// site can't be reached.
fn ffmpeg(work: &Work<'_>, name: &str) -> Result<()> {
    let kind = if IS_ARM { "arm64" } else { "amd64" };
    let url =
        format!("https://ffmpeg.martin-riedl.de/redirect/latest/macos/{kind}/release/{name}.zip");
    let archive = work.dir.join(format!("part-{name}.zip"));
    let newest = work.fetch(&url, &archive).and_then(|()| {
        work.unpack(&archive, &[name])?;
        make_ready(&work.dir.join(name))
    });
    let Err(e) = newest else {
        return Ok(());
    };
    crate::log!("installing {name}: {e}");
    let _ = fs::remove_file(archive);

    let kind = if IS_ARM { "arm64" } else { "x64" };
    let release = Release::newest("eugeneware/ffmpeg-static")?;
    let packed = work.download(release.file(&format!("{name}-darwin-{kind}.gz"))?)?;
    let unpacks = command("/usr/bin/gunzip").arg("-f").arg(&packed).output()?;
    if !unpacks.status.success() {
        let why = String::from_utf8_lossy(&unpacks.stderr);
        return Err(Error(format!(
            "{name} couldn't be unpacked. {}",
            why.trim()
        )));
    }
    put(work, &packed.with_extension(""), name)
}

fn yt_dlp(work: &Work<'_>) -> Result<()> {
    let release = Release::newest("yt-dlp/yt-dlp")?;
    let program = work.download(release.file("yt-dlp_macos")?)?;
    put(work, &program, "yt-dlp")
}

fn github_cli(work: &Work<'_>) -> Result<()> {
    let kind = if IS_ARM { "arm64" } else { "amd64" };
    let end = format!("_macOS_{kind}.zip");
    let release = Release::newest("cli/cli")?;
    let archive = work.download(
        release.best(|name| (name.starts_with("gh_") && name.ends_with(&end)).then_some(()))?,
    )?;
    work.unpack(&archive, &["gh"])?;
    make_ready(&work.dir.join("gh"))
}

fn ani_cli(work: &Work<'_>) -> Result<()> {
    let script = work.dir.join("part-ani-cli");
    work.fetch(ANI_CLI, &script)?;
    let mut start = [0; 2];
    fs::File::open(&script)?.read_exact(&mut start)?;
    if &start != b"#!" {
        return Err(Error::new("What was downloaded isn't ani-cli."));
    }
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755))?;
    work.put(&script, "ani-cli")
}

fn put(work: &Work<'_>, program: &Path, name: &str) -> Result<()> {
    make_ready(program)?;
    work.put(program, name)
}

/// Macs with Apple silicon only run what's signed, which can be done here.
fn make_ready(program: &Path) -> Result<()> {
    fs::set_permissions(program, fs::Permissions::from_mode(0o755))?;
    let sign = |arguments: &[&str]| {
        let mut sign = command("/usr/bin/codesign");
        let said = sign.args(arguments).arg(program).output()?;
        if said.status.success() {
            return Ok(());
        }
        let why = String::from_utf8_lossy(&said.stderr);
        Err(io::Error::other(why.trim().to_owned()))
    };
    sign(&["--verify"])
        .or_else(|_| sign(&["--force", "--sign", "-"]))
        .map_err(|e| Error(format!("It couldn't be signed for this Mac: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths;

    /// Projects move and rename their files: only this shows it.
    #[test]
    #[ignore = "it downloads all of the programs"]
    fn installs_what_runs() {
        let backend = Backend::open_in(tempfile::tempdir().unwrap().path()).unwrap();
        paths::create_private_dir(&paths::programs_dir()).unwrap();
        for (name, program, argument) in [
            ("ffmpeg", "ffmpeg", "-version"),
            ("ffmpeg", "ffprobe", "-version"),
            ("yt-dlp", "yt-dlp", "--version"),
            ("GitHub CLI", "gh", "--version"),
            ("ani-cli", "ani-cli", "--version"),
        ] {
            let program = paths::programs_dir().join(program);
            if !program.exists() {
                install(&backend, name).unwrap();
            }
            let mut run = command(&program);
            // ani-cli wants to know of a player before anything else.
            let ran = run.arg(argument).env("ANI_CLI_PLAYER", "debug").output();
            let ran = ran.unwrap();
            let said = String::from_utf8_lossy(&ran.stderr);
            assert!(ran.status.success(), "{program:?}: {said}");
        }
    }
}
