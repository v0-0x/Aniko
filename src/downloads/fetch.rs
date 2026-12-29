//! Saving a stream: Sabiko downloads files and streams in parts itself, so
//! that they go on where they were cut off. yt-dlp does as much for what's
//! left; ffmpeg starts over.

use std::collections::VecDeque;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use regex::Regex;
use url::Url;

use super::queue::{CANCELED, Download, Downloads, Run};
use super::web::{self, Fetched, Trouble, broke};
use super::{file, hls, parts};
use crate::online::Stream;
use crate::settings::Downloader;
use crate::util::format::{clock, file_size, speed};
use crate::util::process::{Running, command, find_program};
use crate::util::text::regex;
use crate::util::{Error, Result, http};

/// A stream being saved.
pub struct Job<'a> {
    pub downloads: &'a Downloads,
    pub run: &'a Run,
    pub stream: &'a Stream,
    /// The folder for what's there of it.
    pub dir: &'a Path,
}

/// What an address leads to.
enum Kind {
    /// A video in one file, which is to have this ending.
    File(&'static str),
    Parts,
    /// Something for yt-dlp or ffmpeg to find out.
    Unknown,
}

/// Saves a stream as a video, and says how it goes. Goes on with what's there
/// from before, if that's of the same video. Gives the video's file.
pub fn fetch(job: &Job<'_>, downloader: Downloader) -> Fetched<PathBuf> {
    let yt_dlp = find_program("yt-dlp").filter(|_| downloader != Downloader::Ffmpeg);
    let ffmpeg = find_program("ffmpeg");
    let plan = match look(job.stream)? {
        Kind::File(extension) => return file::fetch(job, extension),
        Kind::Parts => hls::plan(job.stream, &job.run.download.quality)?,
        Kind::Unknown => None,
    };
    let is_for_yt_dlp = downloader == Downloader::YtDlp && yt_dlp.is_some();
    match (plan, yt_dlp, ffmpeg) {
        (Some(plan), _, Some(program)) if !is_for_yt_dlp => {
            let index = hls::fetch(job, &plan)?;
            Ok(join(job, &program, &index)?)
        }
        (plan, Some(program), _) => {
            let video = match plan {
                Some(plan) => plan.fingerprint(job.stream)?,
                None => job.stream.url.clone(),
            };
            with_yt_dlp(job, &program, &video)
        }
        (_, None, Some(program)) => {
            job.start_over("ffmpeg")?;
            Ok(with_ffmpeg(job, &program, job.stream)?)
        }
        (_, None, None) => {
            let text = "Downloading this needs yt-dlp or ffmpeg, and neither is installed.";
            Err(Error::new(text).into())
        }
    }
}

/// Looks at how a stream begins.
fn look(stream: &Stream) -> Fetched<Kind> {
    const START: u64 = 1024;
    let Ok(url) = Url::parse(&stream.url) else {
        return Ok(Kind::Unknown);
    };
    let mut answer = web::ask(stream, &url, Some((0, Some(START - 1))))?;
    if !answer.status().is_success() {
        // Some sites only let programs in that they know.
        return Ok(Kind::Unknown);
    }
    let mut start = Vec::new();
    let read = answer.body().take(START).read_to_end(&mut start);
    read.map_err(|_| broke(web::CUT))?;
    let text = start.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&start);
    Ok(match file::extension(&start) {
        Some(extension) => Kind::File(extension),
        None if text.starts_with(b"#EXTM3U") => Kind::Parts,
        None => Kind::Unknown,
    })
}

/// Says what the parts in a folder are of.
const NOTE: &str = "of.txt";

impl Job<'_> {
    /// Whether what's there is of `what`. If not, it's deleted.
    pub fn has(&self, what: &str) -> Result<bool> {
        let note = fs::read_to_string(self.dir.join(NOTE));
        let is_it = note.is_ok_and(|note| note == what);
        if !is_it {
            self.start_over(what)?;
        }
        Ok(is_it)
    }

    /// Deletes what's there, for `what` to come.
    pub fn start_over(&self, what: &str) -> Result<()> {
        parts::empty(self.dir)?;
        self.downloads.update(self.run, |d| d.progress = 0.0);
        parts::write(&self.dir.join(NOTE), what.as_bytes())
    }

    /// Fails once the download was stopped.
    pub fn check(&self) -> Result<()> {
        if self.run.is_stopped() {
            return Err(Error::new(CANCELED));
        }
        Ok(())
    }

    /// Waits before trying for the so manieth time.
    pub fn pause(&self, tries: u32) -> Result<()> {
        const FIRST: Duration = Duration::from_millis(if cfg!(test) { 5 } else { 1000 });
        let until = Instant::now() + FIRST * (1 << tries.saturating_sub(1).min(4));
        while Instant::now() < until {
            self.check()?;
            thread::sleep(Duration::from_millis(100));
        }
        Ok(())
    }

    /// Shows how it goes from here on, with so many bytes there already.
    pub fn meter(&self, bytes: u64) -> Meter<'_> {
        Meter {
            job: self,
            samples: VecDeque::from([(Instant::now(), bytes, None)]),
            shown: None,
        }
    }
}

/// Tells how fast a download is from the last few seconds of it.
pub struct Meter<'a> {
    job: &'a Job<'a>,
    /// How many bytes there were when, and what share of all that was.
    samples: VecDeque<(Instant, u64, Option<f32>)>,
    shown: Option<Instant>,
}

impl Meter<'_> {
    /// How many of its bytes are there. How many it has may not be known.
    pub fn show(&mut self, bytes: u64, of: Option<u64>) {
        let share = of.map(|of| (bytes as f64 / of.max(1) as f64) as f32);
        self.note(bytes, share);
    }

    /// The same when only the share that's there is known.
    pub fn show_share(&mut self, bytes: u64, share: f32) {
        self.note(bytes, Some(share));
    }

    fn note(&mut self, bytes: u64, share: Option<f32>) {
        const WINDOW: Duration = Duration::from_secs(8);
        const EVERY: Duration = Duration::from_millis(400);
        let now = Instant::now();
        if self.shown.is_some_and(|at| now - at < EVERY) {
            return;
        }
        self.shown = Some(now);
        self.samples.push_back((now, bytes, share));
        while self.samples.len() > 2 && now - self.samples[1].0 > WINDOW {
            self.samples.pop_front();
        }
        let (since, bytes_then, share_then) = &mut self.samples[0];
        let share_then = *share_then.get_or_insert(share.unwrap_or(0.0));
        let seconds = (now - *since).as_secs_f64().max(0.1);
        let pace = bytes.saturating_sub(*bytes_then) as f64 / seconds;
        let gained = f64::from(share.unwrap_or(0.0) - share_then);
        self.job.downloads.update(self.job.run, |d| {
            d.speed = if pace > 0.0 {
                speed(pace as i64)
            } else {
                String::new()
            };
            match share {
                Some(share) => d.progress = share,
                None => d.so_far = file_size(bytes.cast_signed()),
            }
            d.left = match share {
                Some(share) if gained > 0.0 => clock(f64::from(1.0 - share) * seconds / gained),
                _ => String::new(),
            };
        });
    }
}

/// What a program means by a line among its errors.
enum Said {
    Nothing,
    Complaint,
    /// What it makes isn't worth having any more, though it goes on.
    Useless,
}

/// Runs a program to its end, and reads what it says as it goes. Returns the
/// last thing it complained about when it fails.
fn follow(
    run: &Run,
    command: &mut Command,
    understand: impl Fn(&str) -> Said + Sync,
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
    let is_useless = AtomicBool::new(false);
    let status = thread::scope(|scope| {
        scope.spawn(|| lines(output, &mut read));
        scope.spawn(|| {
            lines(errors, |line| {
                let said = understand(line);
                if !matches!(said, Said::Nothing) && !is_useless.load(Ordering::Acquire) {
                    line.clone_into(&mut complaint.lock().unwrap_or_else(PoisonError::into_inner));
                    is_useless.store(matches!(said, Said::Useless), Ordering::Release);
                }
            });
        });
        program.wait(|| run.is_stopped() || is_useless.load(Ordering::Acquire))
    })?;
    let complaint = complaint
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner);
    match status {
        _ if is_useless.into_inner() && !run.is_stopped() => Err(Error(complaint)),
        Some(status) if status.success() => Ok(()),
        Some(status) if complaint.is_empty() => Err(Error(format!("{name} failed: {status}"))),
        Some(_) => Err(Error(complaint)),
        None => Err(Error::new(CANCELED)),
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

/// How often it tries to get each part of a video again.
const TRIES: &str = "20";

static YT_DLP_PROGRESS: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^SABIKO\|\s*([\d.]+)%\|([^|]*)\|(.*)$"));

static YT_DLP_PARTS: LazyLock<Regex> = LazyLock::new(|| regex(r"Total fragments: (\d+)"));
/// It tries to get one for the last time.
static YT_DLP_LAST_TRY: LazyLock<Regex> =
    LazyLock::new(|| regex(&format!(r"Retrying fragment (\d+) \({TRIES}/")));
static YT_DLP_MISSING: LazyLock<Regex> = LazyLock::new(|| regex(r"fragment (\d+) not found"));

/// It goes on by itself with what it left, but doesn't look whether that's of
/// the same video: `video` tells.
fn with_yt_dlp(job: &Job<'_>, program: &Path, video: &str) -> Fetched<PathBuf> {
    let Job {
        downloads,
        run,
        stream,
        dir,
    } = *job;
    job.has(&format!("yt-dlp {video}"))?;
    let to = dir.join("video.mp4");
    let mut command = command(program);
    command
        .args(["--newline", "--no-colors", "--no-playlist", "--no-mtime"])
        .args(["-N", "8", "--fragment-retries", TRIES, "--retries", "10"])
        // By itself it leaves out what it can't get, and says it went well.
        .arg("--no-skip-unavailable-fragments")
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
    let mut parts = 0;
    let mut missing = None;
    let read = |line: &str| {
        parts = read_part(&YT_DLP_PARTS, line).unwrap_or(parts);
        missing = missing.or_else(|| read_part(&YT_DLP_LAST_TRY, line));
        if let Some((progress, speed, left)) = read_yt_dlp(line) {
            downloads.update(run, |d| {
                d.progress = progress;
                d.speed = speed;
                d.left = left;
            });
        }
    };
    // Of the errors after a missing part, that one says nothing about it.
    let understand = |line: &str| match line {
        line if line.contains("ERROR") && !line.contains("write to closed file") => Said::Complaint,
        _ => Said::Nothing,
    };
    let done = follow(run, &mut command, understand, read);
    done.map_err(|e| {
        let is_part = e.0.contains("Giving up") || e.0.contains("unable to continue");
        match read_part(&YT_DLP_MISSING, &e.0).or(missing) {
            _ if !is_part || parts == 0 => e,
            Some(part) => is_missing(&format!("Part {part} of {parts} of the video")),
            None => is_missing("A part of the video"),
        }
    })
    .map_err(Trouble::Broke)?;
    is_made(to)
}

/// A video that a program says it made.
fn is_made(video: PathBuf) -> Fetched<PathBuf> {
    if video.is_file() {
        Ok(video)
    } else {
        Err(Error::new("The download ended without a video.").into())
    }
}

pub fn is_missing(what: &str) -> Error {
    Error(format!(
        "{what} couldn't be downloaded, so it wasn't saved. Try again, or download it from another source."
    ))
}

/// The part of the video that a line is about.
fn read_part(pattern: &Regex, line: &str) -> Option<u32> {
    pattern.captures(line)?[1].parse().ok()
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

/// Joins the parts of a stream that are all here.
fn join(job: &Job<'_>, program: &Path, index: &Path) -> Fetched<PathBuf> {
    let video = job.dir.join("video.mp4");
    // Another ffmpeg may still be at one that was killed with Sabiko.
    let _ = fs::remove_file(&video);
    job.downloads.update(job.run, |d| {
        d.clear_pace();
        d.progress = 0.99;
    });
    let mut command = command(program);
    command
        .args(["-y", "-nostdin", "-hide_banner"])
        .args(["-loglevel", "level+warning"])
        .args(["-allowed_extensions", "ALL"]);
    if hls_has(program, "extension_picky") {
        command.args(["-extension_picky", "0"]);
    }
    command.arg("-i").arg(index).args(TO_MP4).arg(&video);
    let understand = |line: &str| match line {
        line if line.contains("[error]") || line.contains("[fatal]") => Said::Complaint,
        _ => Said::Nothing,
    };
    let joined = follow(job.run, &mut command, understand, |_| {});
    joined.map_err(without_levels)?;
    is_made(video)
}

/// What ffmpeg makes of its input.
const TO_MP4: [&str; 8] = [
    "-map",
    "0:v?",
    "-map",
    "0:a?",
    "-c",
    "copy",
    "-movflags",
    "+faststart",
];

fn without_levels(e: Error) -> Error {
    Error(e.0.replace("[error] ", "").replace("[fatal] ", ""))
}

fn with_ffmpeg(job: &Job<'_>, program: &Path, stream: &Stream) -> Fetched<PathBuf> {
    let (downloads, run) = (job.downloads, job.run);
    let to = job.dir.join("video.mp4");
    let length = playlist_length(stream).or_else(|| probe_length(run, program, stream));
    let mut command = command(program);
    command
        .args(["-y", "-nostdin", "-hide_banner"])
        // Parts of the stream it can't get are only a warning to it.
        .args(["-loglevel", "level+warning"])
        .args(["-progress", "pipe:1"])
        .args(input_options(program, stream))
        .args(["-i", &stream.url])
        .args(TO_MP4)
        .arg(&to);
    let mut so_far = 0.0;
    // How many times faster than it plays.
    let mut pace = 0.0;
    let read = |line: &str| match line.split_once('=') {
        // Microseconds, whatever the name says.
        Some(("out_time_us" | "out_time_ms", value)) => {
            if let Ok(done) = value.parse::<f64>().map(|us| us / 1e6)
                && done >= 0.0
            {
                so_far = done;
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
    let tries_again = hls_has(program, "seg_max_retry");
    let understand = |line: &str| match line {
        line if is_cut(line, tries_again) => Said::Useless,
        line if line.contains("[error]") || line.contains("[fatal]") => Said::Complaint,
        _ => Said::Nothing,
    };
    let done = follow(run, &mut command, understand, read);
    done.map_err(|e| {
        if is_cut(&e.0, tries_again) {
            is_missing(&format!(
                "A part of the video after about {}",
                clock(so_far)
            ))
        } else {
            without_levels(e)
        }
    })?;
    is_made(to)
}

/// Whether ffmpeg says that it goes on without a part of the stream. Newer
/// versions, which can try again, say so once they gave it up.
fn is_cut(line: &str, tries_again: bool) -> bool {
    let is_left_out = if tries_again {
        line.contains("failed too many times, skipping")
    } else {
        line.contains("Failed to open segment")
    };
    is_left_out || line.contains("Stream ends prematurely")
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
    // From 7.1 on it refuses the parts of a stream that are named like
    // something else, unless told not to.
    if hls_has(program, "extension_picky") {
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

/// Whether this ffmpeg has an option for streams in parts: older ones don't
/// know them all.
fn hls_has(program: &Path, option: &str) -> bool {
    static HELP: Mutex<Option<String>> = Mutex::new(None);
    let mut known = HELP.lock().unwrap_or_else(PoisonError::into_inner);
    let help = known.get_or_insert_with(|| {
        let help = command(program)
            .args(["-hide_banner", "-h", "demuxer=hls"])
            .output();
        help.map_or_else(
            |_| String::new(),
            |o| String::from_utf8_lossy(&o.stdout).into_owned(),
        )
    });
    help.contains(option)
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
    follow(run, &mut command, |_| Said::Complaint, read).ok()?;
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
    fn tells_what_is_missing() {
        let retry =
            "[download] Got error: HTTP Error 404: Not Found. Retrying fragment 6 (20/20)...";
        assert_eq!(read_part(&YT_DLP_LAST_TRY, retry), Some(6));
        let earlier = retry.replace("(20/", "(2/");
        assert_eq!(read_part(&YT_DLP_LAST_TRY, &earlier), None);
        let gone = "ERROR: fragment 6 not found, unable to continue";
        assert_eq!(read_part(&YT_DLP_MISSING, gone), Some(6));
        let opening = "[hls @ 0x55] [warning] Failed to open segment 5 of playlist 0";
        assert!(is_cut(opening, false) && !is_cut(opening, true));
        let gave_up =
            "[hls @ 0x55] [warning] Segment 5 of playlist 0 failed too many times, skipping";
        assert!(is_cut(gave_up, true));
        let cut = "[http @ 0x55] [error] Stream ends prematurely at 51042, should be 102084";
        assert!(is_cut(cut, true));
        assert!(!is_cut("[mpegts @ 0x55] [warning] Packet corrupt", false));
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
