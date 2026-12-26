//! Saving a stream with yt-dlp or ffmpeg.

use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use regex::Regex;

use super::queue::{Download, Downloads, Run};
use crate::online::Stream;
use crate::settings::Downloader;
use crate::util::format::clock;
use crate::util::process::{Running, command, find_program};
use crate::util::text::regex;
use crate::util::{Error, Result, http};

/// Saves a stream as a video, and says how it goes.
pub fn fetch(
    downloads: &Downloads,
    run: &Run,
    downloader: Downloader,
    stream: &Stream,
    to: &Path,
) -> Result<()> {
    let yt_dlp = find_program("yt-dlp").filter(|_| downloader != Downloader::Ffmpeg);
    match (yt_dlp, find_program("ffmpeg")) {
        (Some(program), _) => with_yt_dlp(downloads, run, &program, stream, to),
        (None, Some(program)) => with_ffmpeg(downloads, run, &program, stream, to),
        (None, None) => Err(Error::new(
            "Downloading needs yt-dlp or ffmpeg, and neither is installed.",
        )),
    }
}

/// Runs a program to its end, and reads what it says as it goes. Returns the
/// last thing it complained about when it fails.
fn follow(
    run: &Run,
    command: &mut Command,
    is_complaint: fn(&str) -> bool,
    mut read: impl FnMut(&str) + Send,
) -> Result<()> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let name = command.get_program().to_string_lossy().into_owned();
    let mut program =
        Running::start(command).map_err(|e| Error(format!("{name} didn't start: {e}")))?;
    let output = program.child().stdout.take();
    let errors = program.child().stderr.take();
    let complaint = Mutex::new(String::new());
    let status = thread::scope(|scope| {
        scope.spawn(|| lines(output, &mut read));
        scope.spawn(|| {
            lines(errors, |line| {
                if is_complaint(line) {
                    line.clone_into(&mut complaint.lock().unwrap_or_else(PoisonError::into_inner));
                }
            });
        });
        program.wait(|| run.is_stopped())
    })?;
    let complaint = complaint
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner);
    match status {
        Some(status) if status.success() => Ok(()),
        Some(status) if complaint.is_empty() => Err(Error(format!("{name} failed: {status}"))),
        Some(_) => Err(Error(complaint)),
        None => Err(Error::new("Canceled")),
    }
}

/// Reads lines, which may end in a carriage return only.
fn lines(from: Option<impl Read>, mut read: impl FnMut(&str)) {
    let Some(from) = from else { return };
    for text in BufReader::new(from).split(b'\n').map_while(Result::ok) {
        let text = String::from_utf8_lossy(&text);
        for line in text.split('\r').map(str::trim).filter(|l| !l.is_empty()) {
            read(line);
        }
    }
}

// --- yt-dlp ---------------------------------------------------------------------

static YT_DLP_PROGRESS: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^SABIKO\|\s*([\d.]+)%\|([^|]*)\|(.*)$"));

fn with_yt_dlp(
    downloads: &Downloads,
    run: &Run,
    program: &Path,
    stream: &Stream,
    to: &Path,
) -> Result<()> {
    let mut command = command(program);
    command
        .args(["--newline", "--no-colors", "--no-playlist", "--no-mtime"])
        .args(["-N", "8", "--fragment-retries", "20", "--retries", "10"])
        .args(["--merge-output-format", "mp4", "--progress-template"])
        .arg("download:SABIKO|%(progress._percent_str)s|%(progress._speed_str)s|%(progress._eta_str)s")
        .arg("-o")
        .arg(to.to_string_lossy().replace('%', "%%"));
    // It doesn't look where Sabiko does.
    if let Some(ffmpeg) = find_program("ffmpeg") {
        command.arg("--ffmpeg-location").arg(ffmpeg);
    }
    if !stream.referrer.is_empty() {
        command.args(["--referer", &stream.referrer]);
    }
    for (name, value) in &stream.headers {
        command.args(["--add-header", &format!("{name}:{value}")]);
    }
    // After "--" comes an address, never one of its options.
    command.args(["--", &stream.url]);
    let read = |line: &str| {
        if let Some((progress, speed, left)) = read_yt_dlp(line) {
            downloads.update(run, |d| {
                d.progress = progress;
                d.speed = speed;
                d.left = left;
            });
        }
    };
    follow(run, &mut command, |line| line.contains("ERROR"), read)
}

fn read_yt_dlp(line: &str) -> Option<(f32, String, String)> {
    let m = YT_DLP_PROGRESS.captures(line)?;
    let percent: f32 = m[1].parse().ok()?;
    // It says "Unknown" or "NA" until it knows.
    let known = |text: &str| match text.trim() {
        "NA" => String::new(),
        text if text.starts_with("Unknown") => String::new(),
        text => text.to_owned(),
    };
    Some((percent / 100.0, known(&m[2]), known(&m[3])))
}

// --- ffmpeg ---------------------------------------------------------------------

fn with_ffmpeg(
    downloads: &Downloads,
    run: &Run,
    program: &Path,
    stream: &Stream,
    to: &Path,
) -> Result<()> {
    let length = playlist_length(stream).or_else(|| probe_length(run, program, stream));
    let mut command = command(program);
    command
        .args(["-y", "-nostdin", "-hide_banner", "-loglevel", "error"])
        .args(["-progress", "pipe:1"])
        .args(input_options(program, stream))
        .args(["-i", &stream.url, "-map", "0:v?", "-map", "0:a?"])
        .args(["-c", "copy", "-movflags", "+faststart"])
        .arg(to);
    // How many times faster than it plays.
    let mut pace = 0.0;
    let read = |line: &str| match line.split_once('=') {
        // Microseconds, whatever the name says.
        Some(("out_time_us" | "out_time_ms", value)) => {
            if let Ok(done) = value.parse::<f64>().map(|us| us / 1e6)
                && done >= 0.0
            {
                downloads.update(run, |d| show_ffmpeg(d, done, length, pace));
            }
        }
        Some(("speed", value)) => {
            let value = value.trim();
            pace = value.trim_end_matches('x').parse().unwrap_or(pace);
            downloads.update(run, |d| value.clone_into(&mut d.speed));
        }
        _ => {}
    };
    follow(run, &mut command, |_| true, read)
}

fn show_ffmpeg(download: &mut Download, done: f64, length: Option<f64>, pace: f64) {
    match length {
        Some(length) => {
            download.progress = (done / length).min(0.99) as f32;
            if pace > 0.0 {
                download.left = clock((length - done).max(0.0) / pace);
            }
        }
        None => download.so_far = clock(done),
    }
}

/// How to ask for the stream, which goes before `-i`.
fn input_options(program: &Path, stream: &Stream) -> Vec<String> {
    let mut options = Vec::new();
    let mut add = |name: &str, value: &str| options.extend([name.to_owned(), value.to_owned()]);
    if is_picky(program) {
        add("-extension_picky", "0");
    }
    if !stream.referrer.is_empty() {
        add("-referer", &stream.referrer);
    }
    let headers: String = stream
        .headers
        .iter()
        .map(|(name, value)| format!("{name}: {value}\r\n"))
        .collect();
    if !headers.is_empty() {
        add("-headers", &headers);
    }
    options
}

/// ffmpeg from 7.1 on refuses the parts of a stream that are named like
/// something else, unless told not to; older ones don't know the option.
fn is_picky(program: &Path) -> bool {
    static IS_PICKY: Mutex<Option<bool>> = Mutex::new(None);
    let mut known = IS_PICKY.lock().unwrap_or_else(PoisonError::into_inner);
    *known.get_or_insert_with(|| {
        let help = command(program)
            .args(["-hide_banner", "-h", "demuxer=hls"])
            .output();
        help.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("extension_picky"))
    })
}

fn probe_length(run: &Run, ffmpeg: &Path, stream: &Stream) -> Option<f64> {
    let length = Arc::new(Mutex::new(None));
    let mut command = command(find_program("ffprobe")?);
    command
        .args(["-v", "error", "-show_entries", "format=duration"])
        .args(["-of", "default=nw=1:nk=1"])
        .args(input_options(ffmpeg, stream))
        .arg(&stream.url);
    let read = |line: &str| {
        *length.lock().unwrap_or_else(PoisonError::into_inner) = line.parse().ok();
    };
    follow(run, &mut command, |_| true, read).ok()?;
    let length = *length.lock().unwrap_or_else(PoisonError::into_inner);
    length.filter(|l| *l > 0.0)
}

/// How long the stream is by its playlist, or by the first of those in it.
fn playlist_length(stream: &Stream) -> Option<f64> {
    let mut url = url::Url::parse(&stream.url).ok()?;
    let headers = || {
        let own = stream.headers.iter().map(|(k, v)| (k.as_str(), v.as_str()));
        own.chain([("Referer", stream.referrer.as_str())])
    };
    for _ in 0..2 {
        let start = http::get_start(url.as_str(), headers(), Duration::from_secs(20)).ok()?;
        match read_playlist(&start)? {
            Playlist::Parts(length) => return Some(length).filter(|l| *l > 0.0),
            Playlist::Variant(variant) => url = url.join(&variant).ok()?,
        }
    }
    None
}

#[derive(Debug, PartialEq)]
enum Playlist {
    /// The length of all its parts.
    Parts(f64),
    /// The first of the streams it has to choose from.
    Variant(String),
}

fn read_playlist(text: &str) -> Option<Playlist> {
    let text = text.trim_start_matches('\u{feff}');
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    if lines.next()? != "#EXTM3U" {
        return None;
    }
    let mut length = 0.0;
    let mut variant_follows = false;
    for line in lines {
        if let Some(part) = line.strip_prefix("#EXTINF:") {
            let seconds = part.split(',').next().unwrap_or_default().trim();
            length += seconds.parse::<f64>().unwrap_or(0.0).max(0.0);
        } else if line.starts_with("#EXT-X-STREAM-INF") {
            variant_follows = true;
        } else if variant_follows && !line.starts_with('#') {
            return Some(Playlist::Variant(line.to_owned()));
        }
    }
    Some(Playlist::Parts(length))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_yt_dlp_says() {
        assert_eq!(
            read_yt_dlp("SABIKO|  12.5%|  3.20MiB/s|00:42"),
            Some((0.125, "3.20MiB/s".into(), "00:42".into()))
        );
        let unknown = read_yt_dlp("SABIKO|0.0%|Unknown B/s|Unknown").unwrap();
        assert_eq!(unknown, (0.0, String::new(), String::new()));
        assert_eq!(read_yt_dlp("[hlsnative] Total fragments: 5"), None);
    }

    #[test]
    fn adds_up_a_playlist() {
        let parts = "#EXTM3U\n#EXTINF:9.5,\na.ts\n#EXTINF:0.5,x\nb.ts\n";
        assert_eq!(read_playlist(parts), Some(Playlist::Parts(10.0)));
        let choice = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\n1080/index.m3u8\n";
        assert_eq!(
            read_playlist(choice),
            Some(Playlist::Variant("1080/index.m3u8".into()))
        );
        assert_eq!(read_playlist("\0\0\0 ftypisom"), None);
    }
}
