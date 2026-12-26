//! What installs each program on Windows: its own release, or the build its
//! page leads to.

use std::env;
use std::fs;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use regex::Regex;

use super::download::{Release, Work, move_patiently};
use crate::anicli::find_shell;
use crate::backend::Backend;
use crate::util::process::{Running, command};
use crate::util::text::regex;
use crate::util::{Error, Result};

const ANI_CLI: &str = "https://raw.githubusercontent.com/pystardust/ani-cli/master/ani-cli";
/// How Git is asked to unpack itself, and how long it gets: without a window
/// and without setting itself up after, or as it does it by itself.
const WAYS_TO_UNPACK: [(&[&str], Duration); 2] = [
    (&["-y", "-gm2", "-nr"], Duration::from_secs(6 * 60)),
    (&["-y"], Duration::from_secs(12 * 60)),
];

pub fn can_install(program: &str) -> bool {
    matches!(
        program,
        "ani-cli" | "ffmpeg" | "yt-dlp" | "mpv" | "GitHub CLI"
    )
}

pub fn install(backend: &Backend, program: &'static str) -> Result<()> {
    let work = &Work::new(backend, program)?;
    sweep(&work.dir);
    match program {
        "ani-cli" => ani_cli(work),
        // It's replaced every day: what doesn't match may be the next one's.
        "ffmpeg" => ffmpeg(work)
            .or_else(|_| ffmpeg(work))
            .or_else(|e| other_ffmpeg(work).map_err(|_| e)),
        "yt-dlp" => yt_dlp(work),
        "mpv" => mpv(work),
        "GitHub CLI" => github_cli(work),
        name => Err(Error(format!("{name} can't be installed from here."))),
    }
}

/// Removes what was left when Sabiko ended before it was done.
fn sweep(dir: &Path) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with("part-") {
            let path = entry.path();
            let _ = fs::remove_file(&path).or_else(|_| fs::remove_dir_all(&path));
        }
    }
}

/// The builds ffmpeg's own page leads to: of its newest version, or of its
/// code as it is.
fn ffmpeg(work: &Work<'_>) -> Result<()> {
    static VERSION: LazyLock<Regex> =
        LazyLock::new(|| regex(r"^ffmpeg-n(\d+)\.(\d+)-latest-win64-gpl-[\d.]+\.zip$"));
    let release = Release::newest("BtbN/FFmpeg-Builds")?;
    let build = release.best(|name| {
        if name == "ffmpeg-master-latest-win64-gpl.zip" {
            return Some((0, 0));
        }
        let version = VERSION.captures(name)?;
        Some((version[1].parse::<u32>().ok()?, version[2].parse().ok()?))
    })?;
    let archive = work.download(build)?;
    work.unpack(&archive, &["ffprobe.exe", "ffmpeg.exe"])
}

/// The builds winget installs, for when the others can't be had.
fn other_ffmpeg(work: &Work<'_>) -> Result<()> {
    let release = Release::newest("GyanD/codexffmpeg")?;
    let name = format!("ffmpeg-{}-essentials_build.zip", release.tag_name);
    let archive = work.download(release.file(&name)?)?;
    work.unpack(&archive, &["ffprobe.exe", "ffmpeg.exe"])
}

fn yt_dlp(work: &Work<'_>) -> Result<()> {
    let release = Release::newest("yt-dlp/yt-dlp")?;
    let program = work.download(release.file("yt-dlp.exe")?)?;
    work.put(&program, "yt-dlp.exe")
}

fn github_cli(work: &Work<'_>) -> Result<()> {
    let release = Release::newest("cli/cli")?;
    let archive = work.download(release.best(|name| {
        let is_it = name.starts_with("gh_") && name.ends_with("_windows_amd64.zip");
        is_it.then_some(())
    })?)?;
    work.unpack(&archive, &["gh.exe"])
}

/// mpv's own build. It needs Microsoft's runtime, which most computers have.
fn mpv(work: &Work<'_>) -> Result<()> {
    let system = env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let system = Path::new(&system).join("System32");
    let runtime = ["vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll"];
    if !runtime.iter().all(|file| system.join(file).is_file()) {
        return Err(Error::new(
            "mpv needs Microsoft's Visual C++ runtime. Install that first, from aka.ms/vs/17/release/vc_redist.x64.exe.",
        ));
    }
    let release = Release::newest("mpv-player/mpv")?;
    let name = format!("mpv-{}-x86_64-pc-windows-msvc.zip", release.tag_name);
    let archive = work.download(release.file(&name)?)?;
    work.unpack(&archive, &["vulkan-1.dll", "mpv.exe"])
}

/// The script as its page has it, and Git for the shell that runs it.
fn ani_cli(work: &Work<'_>) -> Result<()> {
    if find_shell().is_none() {
        git(work)?;
    }
    let script = work.dir.join("part-ani-cli");
    work.fetch(ANI_CLI, &script)?;
    let mut start = [0; 2];
    fs::File::open(&script)?.read_exact(&mut start)?;
    if &start != b"#!" {
        return Err(Error::new("What was downloaded isn't ani-cli."));
    }
    work.put(&script, "ani-cli")
}

fn git(work: &Work<'_>) -> Result<()> {
    let release = Release::newest("git-for-windows/git")?;
    let portable = release.best(|name| {
        let is_it = name.starts_with("PortableGit-") && name.ends_with("-64-bit.7z.exe");
        is_it.then_some(())
    })?;
    let archive = work.download(portable)?;
    work.say("Unpacking Git…", None);
    // Elsewhere first: half of it would look like all of it.
    let to = work.dir.join("part-git");
    let [first, second] = WAYS_TO_UNPACK;
    unpack_git(&archive, &to, first)
        .or_else(|_| unpack_git(&archive, &to, second))
        .map_err(|e| Error(format!("Git for Windows couldn't be unpacked: {e}")))?;
    let place = work.dir.join("git");
    if place.exists() {
        fs::remove_dir_all(&place)?;
    }
    move_patiently(&to, &place)?;
    let _ = fs::remove_file(archive);
    Ok(())
}

fn unpack_git(archive: &Path, to: &Path, (how, limit): (&[&str], Duration)) -> Result<()> {
    if to.exists() {
        fs::remove_dir_all(to)?;
    }
    let mut unpacks = command(archive);
    // It reads its line itself, and wants the quotes just there.
    unpacks.args(how).raw_arg(format!("-o\"{}\"", to.display()));
    let started = Instant::now();
    let status = Running::start(&mut unpacks)?.wait(|| started.elapsed() > limit)?;
    match status {
        None => Err(Error::new("it took too long.")),
        Some(status) if !status.success() => Err(Error(format!("it ended with {status}."))),
        Some(_) if !to.join(r"bin\bash.exe").is_file() => Err(Error::new("its bash isn't there.")),
        Some(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::thread;

    use super::*;
    use crate::paths;
    use crate::util::socket;

    /// Whether an mpv says how it is through its pipe.
    fn answers(mpv: &Path) -> bool {
        let dir = tempfile::tempdir().unwrap();
        let address = socket::address(dir.path());
        let mut mpv = command(mpv);
        mpv.args(["--no-config", "--idle", "--vo=null", "--ao=null"]);
        mpv.arg(format!("--input-ipc-server={}", address.display()));
        let _mpv = Running::start(&mut mpv).unwrap();
        let connects = || {
            thread::sleep(Duration::from_millis(200));
            socket::connect(&address, Some(Duration::from_secs(5))).ok()
        };
        let mut pipe = (0..50).find_map(|_| connects()).unwrap();
        pipe.write_all(b"{\"command\":[\"get_property\",\"idle-active\"]}\n")
            .unwrap();
        let mut lines = BufReader::new(pipe).lines().map_while(Result::ok);
        lines.any(|line| line.contains("\"data\":true"))
    }

    /// Projects move and rename their files: only this shows it.
    #[test]
    #[ignore = "it downloads all of the programs"]
    fn installs_what_runs() {
        let backend = Backend::open_in(tempfile::tempdir().unwrap().path()).unwrap();
        paths::create_private_dir(&paths::programs_dir()).unwrap();
        for (name, program, argument) in [
            ("ffmpeg", "ffmpeg.exe", "-version"),
            ("ffmpeg", "ffprobe.exe", "-version"),
            ("yt-dlp", "yt-dlp.exe", "--version"),
            ("mpv", "mpv.exe", "--version"),
            ("GitHub CLI", "gh.exe", "--version"),
        ] {
            let program = paths::programs_dir().join(program);
            if !program.exists() {
                install(&backend, name).unwrap();
            }
            let ran = command(&program).arg(argument).output().unwrap();
            assert!(ran.status.success(), "{program:?}");
        }
        other_ffmpeg(&Work::new(&backend, "ffmpeg").unwrap()).unwrap();
        assert!(answers(&paths::programs_dir().join("mpv.exe")));
        // Also where there's a Git already.
        git(&Work::new(&backend, "ani-cli").unwrap()).unwrap();
        install(&backend, "ani-cli").unwrap();
        let shell = paths::programs_dir().join(r"git\bin\bash.exe");
        let script = paths::programs_dir().join("ani-cli");
        let ran = command(&shell).arg(script).arg("--version").output();
        assert!(ran.unwrap().status.success());
    }
}
