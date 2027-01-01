//! Videos for players that can't play them as they are: what's in a file,
//! what a player can do with it, and ffmpeg to change the rest.
//!
//! Nothing here knows who asks: a browser, a TV or another computer.

mod convert;
mod embedded;
mod hls;
mod plan;
mod probe;
mod seek;
mod subtitles;
mod thumbs;

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

pub use convert::{Conversion, convert};
pub use embedded::{Embedded, Part, Track};
pub use hls::{Hls, Start};
pub use plan::{Caps, How, Method, Plan, decide};
pub use probe::{Probe, Stream, probe, probe_file};
pub use seek::{Unsure, start};
pub use subtitles::{external_file, external_subtitles, fonts, read as read_subtitles, to_vtt};
pub use thumbs::Thumbs;

use serde::Serialize;

use crate::settings::TranscodeSettings;
use crate::util::process::{Running, command, find_program};
use crate::util::{Error, Result};

/// What ffmpeg reads: a file, or an address on the web.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Input {
    pub address: String,
    /// Sent when it's an address.
    pub headers: Vec<(String, String)>,
}

impl Input {
    pub fn file(path: impl Into<String>) -> Self {
        Self {
            address: path.into(),
            headers: Vec::new(),
        }
    }

    /// The arguments for ffmpeg's and ffprobe's next input.
    fn arguments(&self) -> Vec<String> {
        let mut arguments = Vec::new();
        if !self.headers.is_empty() {
            let lines = self.headers.iter().map(|(n, v)| format!("{n}: {v}\r\n"));
            arguments.extend(["-headers".to_owned(), lines.collect()]);
        }
        if self.is_web() {
            // One that breaks off is asked for again, from where it was.
            let again = ["-reconnect", "1", "-reconnect_streamed", "1"];
            arguments.extend(again.map(String::from));
        }
        // A file's name may look like some other kind of address.
        let start = if self.is_web() { "" } else { "file:" };
        arguments.extend(["-i".to_owned(), format!("{start}{}", self.address)]);
        arguments
    }

    pub fn is_web(&self) -> bool {
        self.address.starts_with("http")
    }
}

/// ffmpeg, silent but for what goes wrong.
fn ffmpeg(settings: &TranscodeSettings) -> Result<Command> {
    let program = find_program(&settings.ffmpeg_path).ok_or_else(|| {
        Error::new("ffmpeg isn't installed. It's needed to convert videos: install it, or set where it is in Settings › Players & conversion.")
    })?;
    let mut command = command(program);
    command
        .args(["-hide_banner", "-loglevel", "error", "-nostdin"])
        .stdin(Stdio::null());
    Ok(command)
}

fn ffprobe(settings: &TranscodeSettings) -> Result<Command> {
    let program = find_program(&settings.ffprobe_path).ok_or_else(|| {
        Error::new("ffprobe isn't installed. It comes with ffmpeg: install that, or set where it is in Settings › Players & conversion.")
    })?;
    let mut command = command(program);
    command.args(["-v", "error"]).stdin(Stdio::null());
    Ok(command)
}

/// The versions of the programs there are.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Programs {
    pub ffmpeg: Option<String>,
    pub ffprobe: Option<String>,
}

pub fn programs(settings: &TranscodeSettings) -> Programs {
    let version = |command: Result<Command>| {
        let said = output(command.ok()?.arg("-version"), Duration::from_secs(10)).ok()?;
        // Like "ffmpeg version 6.1.1 Copyright (c) …".
        let said = String::from_utf8_lossy(&said).into_owned();
        said.split_whitespace().nth(2).map(str::to_owned)
    };
    Programs {
        ffmpeg: version(ffmpeg(settings)),
        ffprobe: version(ffprobe(settings)),
    }
}

/// What a program said went wrong: its last line.
fn complaint(said: &[u8]) -> String {
    let said = String::from_utf8_lossy(said);
    said.trim().lines().last().unwrap_or("").to_owned()
}

/// The most that's kept of what a program says goes wrong.
const MAX_COMPLAINTS: usize = 8 << 10;

/// Reads all of it, as a program waits once nobody does, and keeps the start.
fn read_complaints(mut from: impl Read) -> Vec<u8> {
    let mut kept = Vec::new();
    let mut buffer = [0; 4096];
    while let Ok(n @ 1..) = from.read(&mut buffer) {
        let room = MAX_COMPLAINTS.saturating_sub(kept.len());
        kept.extend_from_slice(&buffer[..n.min(room)]);
    }
    kept
}

/// Runs a program to its end, and returns what it wrote.
fn output(command: &mut Command, within: Duration) -> Result<Vec<u8>> {
    let name = Path::new(command.get_program()).file_stem();
    let name = name.unwrap_or_default().to_string_lossy().into_owned();
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut running =
        Running::start(command).map_err(|e| Error(format!("{name} couldn't be started: {e}")))?;
    let (out, err) = (running.child().stdout.take(), running.child().stderr.take());
    let started = Instant::now();
    thread::scope(|scope| {
        let complaints = scope.spawn(|| err.map(read_complaints).unwrap_or_default());
        let written = scope.spawn(|| {
            let mut written = Vec::new();
            let read = out.map(|mut out| out.read_to_end(&mut written));
            read.transpose().map(|_| written)
        });
        let ended = running.wait(|| started.elapsed() > within)?;
        let complaints = complaints.join().unwrap_or_default();
        let written = written
            .join()
            .map_err(|_| Error(format!("{name} couldn't be read")))??;
        match ended {
            None => Err(Error(format!("{name} took too long to read the file."))),
            Some(status) if !status.success() => Err(Error(match complaint(&complaints) {
                text if text.is_empty() => format!("{name} couldn't read the file ({status})."),
                text => format!("{name} couldn't read the file: {text}"),
            })),
            Some(_) => Ok(written),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_inputs() {
        let file = Input::file("/a/http: b.mkv").arguments();
        assert_eq!(file, ["-i", "file:/a/http: b.mkv"]);
        let web = Input {
            address: "https://a.example/v.m3u8".into(),
            headers: vec![("Referer".into(), "https://b/".into())],
        };
        let arguments = web.arguments();
        assert_eq!(arguments[..2], ["-headers", "Referer: https://b/\r\n"]);
        assert_eq!(arguments[arguments.len() - 1], "https://a.example/v.m3u8");
    }

    #[test]
    fn stops_what_takes_too_long() {
        let within = Duration::from_millis(100);
        let (shell, flag, sleep) = if cfg!(windows) {
            ("cmd", "/c", "ping -n 20 127.0.0.1")
        } else {
            ("sh", "-c", "sleep 20")
        };
        let run = |script, within| output(Command::new(shell).args([flag, script]), within);
        let slow = run(sleep, within);
        assert!(slow.unwrap_err().0.contains("too long"));
        let failed = run("echo no>&2&& exit 1", within * 20).unwrap_err();
        assert_eq!(failed.0, format!("{shell} couldn't read the file: no"));
        let fine = run("echo a", within * 20).unwrap();
        assert_eq!(fine.trim_ascii(), b"a");
    }
}
